//! The audio thread. Nothing in here allocates, locks or waits for the rest of
//! the program: settings come in and spent objects go out through lock-free queues.
use crate::sounds::Player;
use crate::stream::{Capture, Event, Feed, Frame, ProAudio};
use crate::tape::TapeFrame;
use rtrb::{Consumer, Producer};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;
use vv_dsp::aec::EchoCanceller;
use vv_dsp::chain::VoiceChain;
use vv_dsp::clarity::Clarity;
use vv_dsp::denoise::Denoiser;
use vv_dsp::dynamics::{Gate, Limiter};
use vv_dsp::filter::Biquad;
use vv_dsp::params::VoiceParams;
use vv_dsp::{db, SR};

pub const BLOCK: usize = 480;
pub const MAX_PLAYERS: usize = 24;

/// Every value the audio thread needs from the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live {
    pub mic_gain: f32,
    pub out_gain: f32,
    pub gate: bool,
    pub gate_db: f32,
    pub denoise: f32,
    pub clarity: bool,
    pub muted: bool,
    pub ptt: bool,
    pub voice: VoiceParams,
    pub monitor_voice: bool,
    pub monitor_gain: f32,
    pub sound_gain: f32,
    pub sound_monitor_gain: f32,
    pub sounds_to_mic: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self { mic_gain: 1.0, out_gain: 1.0, gate: false, gate_db: -50.0, denoise: 0.0, clarity: false, muted: false, ptt: false, voice: VoiceParams::default(),
            monitor_voice: false, monitor_gain: 1.0, sound_gain: 1.0, sound_monitor_gain: 1.0, sounds_to_mic: true }
    }
}

pub enum Cmd {
    Live(Live),
    Talk(bool),
    Play(Box<Player>),
    Stop(u64),
    StopAll,
    Pause(u64, bool),
    PauseAll(bool),
    Gain(u64, f32),
    Loop(u64, bool),
    /// position in frames
    Seek(u64, usize),
    Out(usize, Option<Producer<Frame>>),
    /// What the speakers play, for removing the echo
    System(Option<Box<Feed>>),
    /// What the user hears, for replays and recordings
    Heard(Option<Box<Feed>>),
    Tape(Option<(Producer<TapeFrame>, Arc<Event>)>),
    Aec(Option<Box<EchoCanceller>>),
    Denoise(Option<Box<Denoiser>>),
    Chain(Box<VoiceChain>),
}

/// Things the audio thread is finished with; freed by the control thread.
#[allow(dead_code)]
pub enum Trash {
    Player(Box<Player>),
    Cmd(Cmd),
}

#[derive(Default)]
pub struct Meter(AtomicU32);
impl Meter {
    pub fn peak(&self, v: f32) {
        if v > f32::from_bits(self.0.load(Relaxed)) {
            self.0.store(v.to_bits(), Relaxed);
        }
    }
    /// Highest value since the last call.
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
}

#[derive(Default)]
pub struct Slot {
    pub key: AtomicU64,
    pub pos: AtomicU32,
    pub paused: AtomicBool,
}

pub struct Meters {
    pub input: Meter,
    pub voice: Meter,
    pub output: Meter,
    pub sounds: Meter,
    pub heard: Meter,
    pub reduction: Meter,
    pub load: Meter,
    pub load_max: Meter,
    pub gate_open: AtomicBool,
    pub clipped: AtomicU32,
    pub blocks: AtomicU64,
    pub latency: AtomicU32,
    pub mic_period: AtomicU32,
    pub talking: AtomicBool,
    pub slots: [Slot; MAX_PLAYERS],
}
impl Default for Meters {
    fn default() -> Self {
        Self { input: Meter::default(), voice: Meter::default(), output: Meter::default(), sounds: Meter::default(), heard: Meter::default(), reduction: Meter::default(),
            load: Meter::default(), load_max: Meter::default(), gate_open: AtomicBool::new(false),
            clipped: AtomicU32::new(0), blocks: AtomicU64::new(0), latency: AtomicU32::new(0), mic_period: AtomicU32::new(0),
            talking: AtomicBool::new(false), slots: std::array::from_fn(|_| Slot::default()) }
    }
}

pub struct Core {
    pub rx: Consumer<Cmd>,
    pub trash: Producer<Trash>,
    pub meters: Arc<Meters>,
    live: Live,
    chain: Box<VoiceChain>,
    players: Vec<Box<Player>>,
    outs: [Option<Producer<Frame>>; 2],
    system: Option<Box<Feed>>,
    heard: Option<Box<Feed>>,
    tape: Option<(Producer<TapeFrame>, Arc<Event>)>,
    tape_n: usize,
    aec: Option<Box<EchoCanceller>>,
    denoise: Option<Box<Denoiser>>,
    clarity: Clarity,
    hp: [Biquad; 2],
    gate: Gate,
    talk: bool,
    talk_tail: u32,
    voice_gain: f32,
    mic_g: f32,
    #[cfg(feature = "testmic")]
    test: TestMic,
    quiet: u32,
    lim: [Limiter; 2],
    load: f32,
    chan: [f32; 2],
}

const SILENT: [Frame; BLOCK] = [[0.0; 2]; BLOCK];

impl Core {
    pub fn new(rx: Consumer<Cmd>, trash: Producer<Trash>, meters: Arc<Meters>, min_f0: f32) -> Self {
        let mut hp = [Biquad::identity(); 2];
        hp[0].highpass(70.0, 0.541);
        hp[1].highpass(70.0, 1.307);
        Self {
            rx,
            trash,
            meters,
            live: Live::default(),
            chain: Box::new(VoiceChain::new(min_f0)),
            players: Vec::with_capacity(MAX_PLAYERS),
            outs: [None, None],
            system: None,
            heard: None,
            tape: None,
            tape_n: 0,
            aec: None,
            denoise: None,
            clarity: Clarity::default(),
            hp,
            gate: Gate::default(),
            talk: false,
            talk_tail: 0,
            voice_gain: 0.0,
            mic_g: 1.0,
            #[cfg(feature = "testmic")]
            test: TestMic::new(),
            quiet: 0,
            lim: Default::default(),
            load: 0.0,
            chan: [0.0; 2],
        }
    }

    fn bin(&mut self, c: Cmd) {
        let _ = self.trash.push(Trash::Cmd(c));
    }

    fn commands(&mut self) {
        while let Ok(c) = self.rx.pop() {
            match c {
                Cmd::Live(l) => {
                    self.live = l;
                    self.chain.set(&l.voice);
                }
                Cmd::Talk(t) => {
                    if self.talk && !t {
                        // Finish the last syllable.
                        self.talk_tail = (SR * 0.18) as u32;
                    }
                    self.talk = t;
                }
                Cmd::Play(p) => {
                    if self.players.len() >= MAX_PLAYERS {
                        let old = self.players.remove(0);
                        let _ = self.trash.push(Trash::Player(old));
                    }
                    self.players.push(p);
                }
                Cmd::Stop(k) => self.players.iter_mut().filter(|p| p.key == k).for_each(|p| p.stopping = true),
                Cmd::StopAll => self.players.iter_mut().for_each(|p| p.stopping = true),
                Cmd::Pause(k, v) => self.players.iter_mut().filter(|p| p.key == k).for_each(|p| p.paused = v),
                Cmd::PauseAll(v) => self.players.iter_mut().for_each(|p| p.paused = v),
                Cmd::Gain(k, g) => self.players.iter_mut().filter(|p| p.key == k).for_each(|p| p.gain = g),
                Cmd::Loop(k, v) => self.players.iter_mut().filter(|p| p.key == k).for_each(|p| p.looped = v),
                Cmd::Seek(k, n) => self.players.iter_mut().filter(|p| p.key == k && !p.stopping).for_each(|p| {
                    // Not decoded up to there yet: it stays silent until it is.
                    p.pos = if p.buf.done.load(Relaxed) { n.min(p.buf.ready.load(Relaxed)) } else { n };
                    p.fade_in();
                }),
                Cmd::Out(i, p) => {
                    let old = std::mem::replace(&mut self.outs[i], p);
                    self.bin(Cmd::Out(i, old));
                }
                Cmd::System(f) => {
                    let old = std::mem::replace(&mut self.system, f);
                    self.bin(Cmd::System(old));
                }
                Cmd::Heard(f) => {
                    let old = std::mem::replace(&mut self.heard, f);
                    self.bin(Cmd::Heard(old));
                }
                Cmd::Tape(t) => {
                    let old = std::mem::replace(&mut self.tape, t);
                    self.bin(Cmd::Tape(old));
                }
                Cmd::Aec(a) => {
                    let old = std::mem::replace(&mut self.aec, a);
                    self.bin(Cmd::Aec(old));
                }
                Cmd::Denoise(a) => {
                    let old = std::mem::replace(&mut self.denoise, a);
                    self.bin(Cmd::Denoise(old));
                }
                Cmd::Chain(c) => {
                    let old = std::mem::replace(&mut self.chain, c);
                    self.chain.set(&self.live.voice);
                    self.bin(Cmd::Chain(old));
                }
            }
        }
    }

    /// Run until asked to stop. An error means the microphone has gone away.
    pub fn run(&mut self, mut cap: Option<Capture>, ev: &Event, stop: &AtomicBool) -> windows::core::Result<()> {
        let _rt = ProAudio::enter();
        let mut mono = [0f32; BLOCK];
        let mut n = 0;
        self.meters.mic_period.store(cap.as_ref().map_or(0, |c| c.period() as u32), Relaxed);
        let clock = Instant::now();
        let mut made = 0u64;
        while !stop.load(Relaxed) {
            match &mut cap {
                Some(c) => {
                    if !c.wait(100) {
                        // No data for a while: the device is stalled or about to vanish.
                        c.read(|_, _, _| {})?;
                        // Sounds and replays carry on meanwhile.
                        for _ in 0..10 {
                            mono.fill(0.0);
                            self.block(&mut mono);
                        }
                        continue;
                    }
                    let mut err = Ok(());
                    let this = &mut *self;
                    let r = c.read(|d, ch, len| {
                        for i in 0..len {
                            mono[n] = d.map_or(0.0, |d| this.downmix(&d[i * ch..(i + 1) * ch]));
                            n += 1;
                            if n == BLOCK {
                                this.block(&mut mono);
                                n = 0;
                            }
                        }
                    });
                    if n > 0 {
                        self.block(&mut mono[..n]);
                        n = 0;
                    }
                    if r.is_err() {
                        err = r;
                    }
                    err?;
                }
                None => {
                    // No microphone: the soundboard still needs a clock.
                    ev.wait(10);
                    let due = (clock.elapsed().as_secs_f64() * 100.0) as u64;
                    if due > made + 20 {
                        made = due;
                    }
                    while made < due {
                        mono.fill(0.0);
                        self.block(&mut mono);
                        made += 1;
                    }
                }
            }
        }
        Ok(())
    }

    /// Many interfaces put one microphone on the left channel only. Averaging
    /// would halve it, so a dead channel is left out.
    #[inline]
    fn downmix(&mut self, f: &[f32]) -> f32 {
        if f.len() == 1 {
            return f[0];
        }
        for c in 0..2 {
            self.chan[c] = (self.chan[c] * 0.9999).max(f[c].abs());
        }
        let (l, r) = (self.chan[0], self.chan[1]);
        if r < l * 0.02 {
            f[0]
        } else if l < r * 0.02 {
            f[1]
        } else {
            (f[0] + f[1]) * 0.5
        }
    }

    fn block(&mut self, x: &mut [f32]) {
        let t0 = Instant::now();
        self.commands();
        let n = x.len();
        let m = self.meters.clone();
        let live = self.live;
        #[cfg(feature = "testmic")]
        self.test.fill(x);

        let mut pk = 0f32;
        for s in x.iter_mut() {
            self.mic_g += (live.mic_gain - self.mic_g) * 0.001;
            // One broken sample from a driver would stay in every filter for good.
            let v = if s.is_finite() { *s * self.mic_g } else { 0.0 };
            pk = pk.max(v.abs());
            *s = self.hp[0].tick(v);
        }
        for s in x.iter_mut() {
            *s = self.hp[1].tick(*s);
        }
        m.input.peak(pk);
        if pk > 1.0 {
            m.clipped.fetch_add(1, Relaxed);
        }

        if let Some(a) = &mut self.aec {
            let mut sys = SILENT;
            let sys = &mut sys[..n];
            if let Some(f) = &mut self.system {
                f.fill(sys);
            }
            let mut far = [0f32; BLOCK];
            far.iter_mut().zip(sys.iter()).for_each(|(o, f)| *o = (f[0] + f[1]) * 0.5);
            a.process(x, &far[..n]);
        }
        let mut raw = [0f32; BLOCK];
        raw[..n].copy_from_slice(x);
        if let Some(d) = &mut self.denoise {
            d.process(x, live.denoise);
        }
        if live.clarity {
            self.clarity.process(x);
        }
        if live.gate {
            self.gate.process(x, live.gate_db);
            m.gate_open.store(self.gate.open, Relaxed);
        } else {
            m.gate_open.store(true, Relaxed);
        }

        // After three seconds of digital silence every tail is gone and the
        // whole voice chain can rest.
        let e = x.iter().fold(0f32, |a, b| a.max(b.abs()));
        self.quiet = if e < 1e-5 { self.quiet.saturating_add(n as u32) } else { 0 };
        let open = !live.muted && (!live.ptt || self.talk || self.talk_tail > 0);
        if self.quiet < 144_000 {
            self.chain.process(x);
        } else {
            x.fill(0.0);
        }

        // Hearing yourself also works while muted, so a voice can be tried in private.
        let mut mon = SILENT;
        let mon = &mut mon[..n];
        if live.monitor_voice {
            mon.iter_mut().zip(x.iter()).for_each(|(o, v)| *o = [v * live.monitor_gain; 2]);
        }
        self.talk_tail = self.talk_tail.saturating_sub(n as u32);
        m.talking.store(open, Relaxed);
        let mut vp = 0f32;
        for s in x.iter_mut() {
            self.voice_gain = (self.voice_gain + if open { 1.0 / 240.0 } else { -1.0 / 240.0 }).clamp(0.0, 1.0);
            *s *= self.voice_gain * live.out_gain;
            vp = vp.max(s.abs());
        }
        m.voice.peak(vp);

        let (mut sm, mut sp, mut own) = (SILENT, SILENT, SILENT);
        let (sm, sp, own) = (&mut sm[..n], &mut sp[..n], &mut own[..n]);
        let mut i = 0;
        while i < self.players.len() {
            if self.players[i].mix(sm, sp, own) {
                i += 1;
            } else {
                let p = self.players.swap_remove(i);
                let _ = self.trash.push(Trash::Player(p));
            }
        }
        for (i, s) in m.slots.iter().enumerate() {
            match self.players.get(i) {
                Some(p) => {
                    s.pos.store(p.pos as u32, Relaxed);
                    s.paused.store(p.paused, Relaxed);
                    s.key.store(p.key, Relaxed);
                }
                None => s.key.store(0, Relaxed),
            }
        }
        let sg = if live.sounds_to_mic { live.sound_gain } else { 0.0 };
        let (mut op, mut sk) = (0f32, 0f32);
        for i in 0..n {
            let s = sm[i].map(|v| v * sg);
            sk = sk.max(sp[i][0].abs()).max(sp[i][1].abs());
            let o = self.lim[0].tick2([x[i] + s[0], x[i] + s[1]]);
            op = op.max(o[0].abs()).max(o[1].abs());
            // Whatever the settings say, a test is never heard by anyone.
            #[cfg(feature = "testmic")]
            let o = o.map(|_| 0.0);
            if let Some(p) = &mut self.outs[0] {
                let _ = p.push(o);
            }
            let g = live.sound_monitor_gain;
            let o = self.lim[1].tick2([mon[i][0] + sp[i][0] * g + own[i][0], mon[i][1] + sp[i][1] * g + own[i][1]]);
            #[cfg(feature = "testmic")]
            let o = o.map(|v| v * 0.001);
            if let Some(p) = &mut self.outs[1] {
                let _ = p.push(o);
            }
        }
        m.output.peak(op);
        m.sounds.peak(sk);
        m.reduction.set(self.lim[0].reduction);

        if let Some((p, ev)) = &mut self.tape {
            let mut sys = SILENT;
            let sys = &mut sys[..n];
            if let Some(f) = &mut self.heard {
                f.fill(sys);
            }
            let mut pk = 0f32;
            for i in 0..n {
                let g = live.sound_gain;
                pk = pk.max(sys[i][0].abs()).max(sys[i][1].abs()).max(sp[i][0].abs() * g);
                let _ = p.push([raw[i], x[i], sp[i][0] * g, sp[i][1] * g, sys[i][0], sys[i][1]]);
            }
            m.heard.peak(pk);
            self.tape_n += n;
            if self.tape_n >= 9600 {
                self.tape_n = 0;
                ev.set();
            }
        }

        let extra = if self.denoise.is_some() { 960 } else { 0 } + if self.aec.is_some() { 512 } else { 0 };
        m.latency.store((self.chain.latency_samples() + extra + Limiter::LOOK) as u32, Relaxed);
        let used = t0.elapsed().as_secs_f32() / (n as f32 / SR);
        self.load += (used - self.load) * 0.02;
        m.load.set(self.load);
        m.load_max.peak(used);
        m.blocks.fetch_add(1, Relaxed);
    }
}

pub fn gain(d: f32) -> f32 {
    if d <= -59.5 { 0.0 } else { db(d) }
}

/// Automated tests speak with a recording (VANTA_VOICE_TEST_MIC, 48 kHz) instead
/// of the real microphone, which then only sets the pace. Never in a release.
#[cfg(feature = "testmic")]
struct TestMic(Vec<f32>, usize);
#[cfg(feature = "testmic")]
impl TestMic {
    fn new() -> Self {
        let f = std::env::var("VANTA_VOICE_TEST_MIC").ok().and_then(|p| hound::WavReader::open(p).ok());
        Self(f.map(|mut r| r.samples::<i16>().map(|v| v.unwrap_or(0) as f32 / 32768.0).collect()).unwrap_or_default(), 0)
    }
    fn fill(&mut self, x: &mut [f32]) {
        for s in x.iter_mut() {
            *s = self.0.get(self.1).copied().unwrap_or(0.0);
            self.1 = (self.1 + 1) % self.0.len().max(1);
        }
    }
}
