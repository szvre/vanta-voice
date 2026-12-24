//! The audio engine. `Engine` is a handle: every call only queues a message, so
//! the interface can never hold up the sound.
pub mod config;
pub mod core;
pub mod devices;
pub mod encode;
pub mod sounds;
pub mod stream;
pub mod tape;

use crate::core::{gain, Cmd, Core, Live, Meters, Trash, MAX_PLAYERS};
use config::AudioConfig;
use devices::{Cable, DeviceList};
use encode::Format;
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use sounds::{Player, SoundBuf};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use stream::{render_loop, Capture, Event, Feed, Frame, RenderStats};
use tape::{Reply, Sources, Tape, TapeCmd, TapeState};
use vv_dsp::chain::VoiceChain;

/// Players up to this key belong to the app itself: previews and listening back.
pub const APP_KEYS: u64 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    #[default]
    Off,
    Ok,
    Missing,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub health: Health,
    pub name: String,
    pub id: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub mic: Port,
    pub cable: Port,
    /// What to choose in Discord and in games
    pub mic_name: String,
    pub driver: String,
    pub monitor: Port,
    pub devices: DeviceList,
}

pub enum Notice {
    Status,
    Error(String),
    /// The program that was listened to has closed
    Source,
}

pub type Notify = Arc<dyn Fn(Notice) + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Mic,
    Out(usize),
    System,
    Heard,
}

/// Where sound from this PC is taken from
#[derive(Clone, PartialEq)]
enum Ear {
    /// Everything a device plays
    Device(String),
    Program(u32),
    /// Every program except this one: what the user hears, without the user
    Others,
}
impl Ear {
    fn id(&self) -> String {
        match self {
            Self::Device(d) => d.clone(),
            Self::Program(p) => format!("pid:{p}"),
            Self::Others => "others".into(),
        }
    }
}

enum Ctl {
    Config(Box<AudioConfig>),
    Rt(Cmd),
    Devices,
    Died(Part, u32, String),
    Replay(Option<(u32, Sources)>),
    Tape(TapeCmd, bool),
    /// Which program's sound counts as "system audio", 0 for everything
    SystemSource(u32),
    Suspend(bool),
    /// true: the answer to a recording that was asked to start
    TapeCheck(bool),
    Quit,
}

pub struct Shared {
    pub meters: Arc<Meters>,
    pub tape: Arc<TapeState>,
    pub out: [RenderStats; 2],
    pub status: Mutex<Status>,
    /// The program that is listened to, 0 for all of them
    pub source: AtomicU32,
}

pub struct Engine {
    tx: Sender<Ctl>,
    pub shared: Arc<Shared>,
    cache: Mutex<HashMap<PathBuf, (Arc<SoundBuf>, Instant)>>,
    notify: Notify,
    join: Mutex<Option<JoinHandle<()>>>,
}

/// Decoded sounds that stay ready in memory.
const CACHE_BYTES: usize = 48 << 20;

impl Engine {
    pub fn start(cfg: AudioConfig, notify: Notify) -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared { meters: Default::default(), tape: Default::default(), out: Default::default(), status: Default::default(), source: AtomicU32::new(0) });
        let (s, n, t) = (shared.clone(), notify.clone(), tx.clone());
        let join = std::thread::Builder::new()
            .name("vv-control".into())
            .spawn(move || Control::new(cfg.sanitized(), s, n, t).run(rx))
            .ok();
        Self { tx, shared, cache: Mutex::new(HashMap::new()), notify, join: Mutex::new(join) }
    }

    fn send(&self, c: Ctl) {
        let _ = self.tx.send(c);
    }
    pub fn configure(&self, c: AudioConfig) {
        self.send(Ctl::Config(Box::new(c.sanitized())));
    }
    pub fn talk(&self, on: bool) {
        self.send(Ctl::Rt(Cmd::Talk(on)));
    }
    pub fn refresh(&self) {
        self.send(Ctl::Devices);
    }
    /// Release every device, for example while a driver is being installed.
    pub fn suspend(&self, on: bool) {
        self.send(Ctl::Suspend(on));
    }

    pub fn play(&self, key: u64, path: &Path, gain_db: f32, looped: bool, to_mic: bool) {
        let buf = {
            let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            let hit = c.get_mut(path).map(|(b, t)| {
                *t = Instant::now();
                b.clone()
            });
            hit.unwrap_or_else(|| {
                let n = self.notify.clone();
                let b = sounds::load(path, move |e| n(Notice::Error(e)));
                c.insert(path.to_owned(), (b.clone(), Instant::now()));
                let mut total: usize = c.values().map(|(b, _)| b.bytes()).sum();
                while total > CACHE_BYTES && c.len() > 1 {
                    let Some(k) = c.iter().filter(|(p, _)| p.as_path() != path).min_by_key(|(_, v)| v.1).map(|(k, _)| k.clone()) else { break };
                    if let Some((b, _)) = c.remove(&k) {
                        total -= b.bytes();
                        // Still playing? Then its player keeps it alive until the end.
                        if Arc::strong_count(&b) <= 2 {
                            b.cancel.store(true, Relaxed);
                        }
                    }
                }
                b
            })
        };
        self.play_buffer(key, buf, gain_db, looped, to_mic);
    }

    pub fn play_buffer(&self, key: u64, buf: Arc<SoundBuf>, gain_db: f32, looped: bool, to_mic: bool) {
        self.send(Ctl::Rt(Cmd::Play(Box::new(Player::new(key, buf, gain(gain_db), looped, to_mic)))));
    }

    /// Forget a file, for example because it was replaced or could not be read.
    pub fn forget(&self, path: &Path) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).remove(path);
    }
    pub fn stop(&self, key: u64) {
        self.send(Ctl::Rt(Cmd::Stop(key)));
    }
    pub fn stop_all(&self) {
        self.send(Ctl::Rt(Cmd::StopAll));
    }
    pub fn pause(&self, key: u64, on: bool) {
        self.send(Ctl::Rt(Cmd::Pause(key, on)));
    }
    pub fn pause_all(&self, on: bool) {
        self.send(Ctl::Rt(Cmd::PauseAll(on)));
    }
    pub fn sound_gain(&self, key: u64, gain_db: f32) {
        self.send(Ctl::Rt(Cmd::Gain(key, gain(gain_db))));
    }
    pub fn sound_loop(&self, key: u64, on: bool) {
        self.send(Ctl::Rt(Cmd::Loop(key, on)));
    }
    pub fn seek(&self, key: u64, seconds: f32) {
        self.send(Ctl::Rt(Cmd::Seek(key, (seconds.max(0.0) * 48_000.0) as usize)));
    }

    /// (key, seconds played, paused) of everything that plays right now
    pub fn playing(&self) -> Vec<(u64, f32, bool)> {
        self.shared.meters.slots.iter().take(MAX_PLAYERS).filter_map(|s| {
            let k = s.key.load(Relaxed);
            (k != 0).then(|| (k, s.pos.load(Relaxed) as f32 / 48_000.0, s.paused.load(Relaxed)))
        }).collect()
    }

    pub fn replay(&self, on: Option<(u32, Sources)>) {
        self.send(Ctl::Replay(on));
    }
    pub fn system_source(&self, pid: u32) {
        self.send(Ctl::SystemSource(pid));
    }
    pub fn save_replay(&self, path: PathBuf, fmt: Format, kbps: u32, seconds: u32, reply: Reply) {
        self.send(Ctl::Tape(TapeCmd::Save { path, fmt, kbps, seconds, reply }, false));
    }
    pub fn snapshot_replay(&self, f: Box<dyn FnOnce(Vec<Frame>) + Send>) {
        self.send(Ctl::Tape(TapeCmd::Snapshot(f), false));
    }
    pub fn record(&self, path: PathBuf, fmt: Format, kbps: u32, src: Sources, reply: Reply) {
        let reply = self.then_check(reply, true);
        self.send(Ctl::Tape(TapeCmd::Start { path, fmt, kbps, src, reply }, true));
    }
    pub fn pause_recording(&self, on: bool) {
        self.send(Ctl::Tape(TapeCmd::Pause(on), false));
    }
    pub fn stop_recording(&self, reply: Reply) {
        let reply = self.then_check(reply, false);
        self.send(Ctl::Tape(TapeCmd::Stop(reply), false));
    }

    /// Let the recorder close itself once nothing needs it any more.
    fn then_check(&self, reply: Reply, start: bool) -> Reply {
        let tx = self.tx.clone();
        Box::new(move |r| {
            reply(r);
            let _ = tx.send(Ctl::TapeCheck(start));
        })
    }

    pub fn shutdown(&self) {
        self.send(Ctl::Quit);
        if let Some(j) = self.join.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = j.join();
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct AudioThread {
    stop: Arc<AtomicBool>,
    ev: Arc<Event>,
    join: JoinHandle<Core>,
    id: String,
}

struct OutThread {
    stop: Arc<AtomicBool>,
    join: JoinHandle<()>,
    id: String,
}

struct Control {
    cfg: AudioConfig,
    sh: Arc<Shared>,
    notify: Notify,
    tx: Sender<Ctl>,
    cmds: Producer<Cmd>,
    trash: Consumer<Trash>,
    core: Option<Box<Core>>,
    audio: Option<AudioThread>,
    outs: [Option<OutThread>; 2],
    sys: Option<OutThread>,
    heard: Option<OutThread>,
    /// Attempts at "every other program" that failed; Windows before 2004 can't do it
    no_others: u32,
    /// Recordings that were asked for and have not answered yet
    starting: u32,
    sys_pid: u32,
    tape: Option<Tape>,
    replay: Option<(u32, Sources)>,
    rec_system: bool,
    aec_on: bool,
    denoise_on: bool,
    gen: u32,
    retry: Option<(Instant, u32)>,
    suspended: bool,
    last: Live,
}

fn explain(e: &windows::core::Error, what: &str) -> String {
    match e.code().0 as u32 {
        0x8007_0005 => format!("Windows is blocking {what}. Allow it in Settings > Privacy & security > Microphone."),
        0x8889_000A => format!("Another program has taken {what} for itself. Close it or turn off its exclusive mode."),
        0x8889_0004 | 0x8889_0026 => format!("{what} was disconnected."),
        0x8889_0008 => format!("{what} doesn't support shared audio."),
        _ => format!("{what} couldn't be opened ({}).", e.message().trim_end_matches('.')),
    }
}

impl Control {
    fn new(cfg: AudioConfig, sh: Arc<Shared>, notify: Notify, tx: Sender<Ctl>) -> Self {
        let (cp, cc) = RingBuffer::new(1024);
        let (tp, tc) = RingBuffer::new(1024);
        let core = Core::new(cc, tp, sh.meters.clone(), cfg.latency.plan().2);
        Self { cfg, sh, notify, tx, cmds: cp, trash: tc, core: Some(Box::new(core)), audio: None, outs: [None, None], sys: None, heard: None, no_others: 0, starting: 0,
            sys_pid: 0, tape: None, replay: None, rec_system: false, aec_on: false, denoise_on: false, gen: 0, retry: None, suspended: false,
            last: Live::default() }
    }

    fn rt(&mut self, c: Cmd) {
        self.sweep();
        let _ = self.cmds.push(c);
        if let Some(a) = &self.audio {
            a.ev.set();
        }
    }

    fn sweep(&mut self) {
        while self.trash.pop().is_ok() {}
    }

    fn run(mut self, rx: Receiver<Ctl>) {
        devices::com();
        let tx = self.tx.clone();
        let _watch = devices::watch(Arc::new(move || {
            let _ = tx.send(Ctl::Devices);
        }));
        self.route();
        self.live();
        loop {
            // Sleeps until there is something to do. The timeout is only there
            // while a device that failed is waiting for its next attempt.
            let msg = match self.retry {
                Some((at, _)) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match msg {
                Ok(Ctl::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Ctl::Devices) => {
                    // Windows reports one change as a burst; handle it once.
                    std::thread::sleep(Duration::from_millis(120));
                    let later: Vec<Ctl> = rx.try_iter().filter(|m| !matches!(m, Ctl::Devices)).collect();
                    self.route();
                    if later.iter().any(|m| matches!(m, Ctl::Quit)) {
                        break;
                    }
                    later.into_iter().for_each(|m| self.handle(m));
                }
                Err(RecvTimeoutError::Timeout) => {
                    let n = self.retry.take().map_or(0, |r| r.1);
                    self.route();
                    if let Some(r) = &mut self.retry {
                        r.1 = n + 1;
                    }
                }
                Ok(m) => self.handle(m),
            }
        }
        // Dropping the tape first completes a running recording.
        self.rt(Cmd::Tape(None));
        self.tape = None;
        self.close_all();
    }

    fn handle(&mut self, m: Ctl) {
        match m {
            Ctl::Config(c) => {
                let lat = c.latency != self.cfg.latency;
                self.cfg = *c;
                if lat {
                    self.close_all();
                    self.rt(Cmd::Chain(Box::new(VoiceChain::new(self.cfg.latency.plan().2))));
                }
                self.live();
                self.route();
            }
            Ctl::Rt(c) => self.rt(c),
            Ctl::Died(part, gen, why) => self.died(part, gen, why),
            Ctl::Replay(r) => {
                self.replay = r;
                self.tape_state();
                if let (Some(t), true) = (&self.tape, true) {
                    t.send(TapeCmd::Replay(r));
                }
            }
            Ctl::Tape(c, needs) => {
                if let TapeCmd::Start { src, .. } = &c {
                    self.starting += 1;
                    self.rec_system |= src.system;
                }
                if needs {
                    self.open_tape();
                }
                match &self.tape {
                    Some(t) => t.send(c),
                    None => match c {
                        TapeCmd::Save { reply, .. } => reply(Err("Instant replay is switched off.".into())),
                        TapeCmd::Snapshot(f) => f(Vec::new()),
                        TapeCmd::Stop(r) | TapeCmd::Start { reply: r, .. } => r(Err("Nothing is being recorded.".into())),
                        _ => {}
                    },
                }
                if needs {
                    self.route();
                }
            }
            Ctl::SystemSource(p) => {
                if p != self.sys_pid {
                    self.sys_pid = p;
                    self.sh.source.store(p, Relaxed);
                    Self::end(self.heard.take());
                    self.route();
                }
            }
            Ctl::Suspend(s) => {
                self.suspended = s;
                if s {
                    self.close_all();
                }
                self.route();
            }
            Ctl::TapeCheck(start) => {
                self.starting = self.starting.saturating_sub(start as u32);
                if self.starting == 0 && !self.sh.tape.recording.load(Relaxed) {
                    self.rec_system = false;
                }
                self.tape_state();
            }
            Ctl::Devices | Ctl::Quit => {}
        }
    }

    fn live(&mut self) {
        let c = &self.cfg;
        let l = Live {
            mic_gain: gain(c.mic_volume),
            out_gain: gain(c.output_volume),
            gate: c.gate,
            gate_db: c.gate_db,
            denoise: c.noise_reduction,
            clarity: c.clarity,
            muted: c.muted,
            ptt: c.push_to_talk,
            voice: if c.voice_on { c.voice } else { Default::default() },
            monitor_voice: c.monitor_voice,
            monitor_gain: gain(c.monitor_volume),
            sound_gain: gain(c.sound_volume),
            sound_monitor_gain: gain(c.sound_monitor_volume),
            sounds_to_mic: c.sounds_to_mic,
        };
        let (dn, aec) = (c.noise_reduction > 0.01, c.echo_cancel);
        if l != self.last {
            self.last = l;
            self.rt(Cmd::Live(l));
        }
        if dn != self.denoise_on {
            self.denoise_on = dn;
            self.rt(Cmd::Denoise(dn.then(Default::default)));
        }
        if aec != self.aec_on {
            self.aec_on = aec;
            self.rt(Cmd::Aec(aec.then(Default::default)));
        }
        let (mon, st) = (self.monitor_in_system(), &self.sh.tape);
        st.mon_in_system.store(mon, Relaxed);
        st.voice_in_system.store(mon && self.cfg.monitor_voice, Relaxed);
    }

    /// Whether what is recorded from the PC already contains what this app plays.
    fn monitor_in_system(&self) -> bool {
        let m = &self.outs[1];
        m.is_some() && m.as_ref().map(|t| &t.id) == self.heard.as_ref().map(|t| &t.id)
    }

    fn tape_state(&mut self) {
        let need = self.replay.is_some() || self.starting > 0 || self.sh.tape.recording.load(Relaxed);
        if need {
            self.open_tape();
        }
        // A finished recording reports itself shortly after; look again then.
        if !need && self.tape.is_some() {
            self.rt(Cmd::Tape(None));
            self.tape = None;
        }
        self.route();
    }

    fn open_tape(&mut self) {
        if self.tape.is_some() {
            return;
        }
        let (n, tx) = (self.notify.clone(), self.tx.clone());
        let failed = move |e| {
            n(Notice::Error(e));
            let _ = tx.send(Ctl::TapeCheck(false));
        };
        match Tape::spawn(self.sh.tape.clone(), Arc::new(failed)) {
            Ok((t, p, ev)) => {
                self.tape = Some(t);
                self.rt(Cmd::Tape(Some((p, ev))));
            }
            Err(e) => (self.notify)(Notice::Error(format!("The recorder couldn't start: {e}"))),
        }
    }

    fn end(t: Option<OutThread>) {
        if let Some(t) = t {
            t.stop.store(true, Relaxed);
            let _ = t.join.join();
        }
    }

    fn stop_audio(&mut self) {
        if let Some(a) = self.audio.take() {
            a.stop.store(true, Relaxed);
            a.ev.set();
            match a.join.join() {
                Ok(c) => self.core = Some(Box::new(c)),
                Err(_) => self.rebuild(),
            }
        }
    }

    /// The audio thread itself failed: start over with a clean one.
    fn rebuild(&mut self) {
        let (cp, cc) = RingBuffer::new(1024);
        let (tp, tc) = RingBuffer::new(1024);
        self.cmds = cp;
        self.trash = tc;
        self.core = Some(Box::new(Core::new(cc, tp, self.sh.meters.clone(), self.cfg.latency.plan().2)));
        self.last = Live::default();
        self.denoise_on = false;
        self.aec_on = false;
        for i in 0..2 {
            Self::end(self.outs[i].take());
        }
        Self::end(self.sys.take());
        Self::end(self.heard.take());
        self.live();
        if self.tape.take().is_some() {
            self.open_tape();
            if let (Some(t), Some(r)) = (&self.tape, self.replay) {
                t.send(TapeCmd::Replay(Some(r)));
            }
        }
        (self.notify)(Notice::Error("The audio engine hit a problem and restarted itself.".into()));
    }

    fn close_all(&mut self) {
        self.stop_audio();
        for i in 0..2 {
            Self::end(self.outs[i].take());
        }
        Self::end(self.sys.take());
        Self::end(self.heard.take());
    }

    fn died(&mut self, part: Part, gen: u32, why: String) {
        // Messages from threads that have been replaced since are old news.
        match part {
            // The thread carries on without a microphone; the next attempt replaces it.
            Part::Mic if gen == self.gen => {
                if let Some(a) = &mut self.audio {
                    a.id = "lost".into();
                }
            }
            Part::Out(i) => {
                if self.outs[i].as_ref().is_some_and(|t| t.join.is_finished()) {
                    Self::end(self.outs[i].take());
                } else {
                    return;
                }
            }
            Part::System => {
                if self.sys.as_ref().is_some_and(|t| t.join.is_finished()) {
                    Self::end(self.sys.take());
                } else {
                    return;
                }
            }
            Part::Heard => {
                if self.heard.as_ref().is_some_and(|t| t.join.is_finished()) {
                    let t = self.heard.take();
                    if t.as_ref().is_some_and(|t| t.id == Ear::Others.id()) {
                        self.no_others += gen;
                    }
                    Self::end(t);
                } else {
                    return;
                }
            }
            _ => return,
        }
        if let Ok(mut s) = self.sh.status.lock() {
            let p = match part {
                Part::Mic => Some(&mut s.mic),
                Part::Out(0) => Some(&mut s.cable),
                Part::Out(_) => Some(&mut s.monitor),
                Part::System | Part::Heard => None,
            };
            if let Some(p) = p {
                p.health = Health::Error;
                p.message = why;
            }
        }
        (self.notify)(Notice::Status);
        let n = self.retry.map_or(0, |r| r.1);
        let wait = [400, 1000, 2500, 5000, 10_000][(n as usize).min(4)];
        self.retry = Some((Instant::now() + Duration::from_millis(wait), n));
    }

    /// Compare what should be running with what is, and change only the difference.
    fn route(&mut self) {
        let list = devices::list().unwrap_or_default();
        let c = self.cfg.clone();
        let (period, slack, _) = c.latency.plan();
        let mut st = Status { devices: list.clone(), ..Default::default() };

        // The virtual microphone's own ends can never be the source or the
        // monitor: that would be a feedback loop.
        let cable: Option<Cable> = devices::find_cable(&list.inputs, &list.outputs, Some(&c.virtual_out));
        let mic = list.inputs.iter().find(|d| d.id == c.input && !d.is_virtual)
            .or_else(|| list.inputs.iter().find(|d| d.is_default && !d.is_virtual))
            .or_else(|| list.inputs.iter().find(|d| !d.is_virtual));
        let mon = list.outputs.iter().find(|d| d.id == c.monitor && !d.is_virtual)
            .or_else(|| list.outputs.iter().find(|d| d.is_default && !d.is_virtual))
            .or_else(|| list.outputs.iter().find(|d| !d.is_virtual));
        st.devices.cable = cable.clone();

        if self.suspended {
            (self.set(st))();
            return;
        }

        // Playback first, so there is somewhere to send the first block.
        let wants = [cable.as_ref().map(|c| c.render_id.clone()), mon.map(|d| d.id.clone())];
        for (i, want) in wants.iter().enumerate() {
            if self.outs[i].as_ref().map(|t| &t.id) == want.as_ref() && self.outs[i].as_ref().is_none_or(|t| !t.join.is_finished()) {
                continue;
            }
            Self::end(self.outs[i].take());
            self.rt(Cmd::Out(i, None));
            let Some(id) = want else { continue };
            let (p, q) = RingBuffer::<Frame>::new(16384);
            self.rt(Cmd::Out(i, Some(p)));
            let stop = Arc::new(AtomicBool::new(false));
            let (s2, id2, sh, tx) = (stop.clone(), id.clone(), self.sh.clone(), self.tx.clone());
            let block = period.unwrap_or(480) as usize;
            let what = if i == 0 { "The virtual microphone" } else { "The headphones or speakers" };
            let join = std::thread::Builder::new().name(format!("vv-out{i}")).spawn(move || {
                if let Err(e) = render_loop(&id2, period, slack, block.max(240), q, &s2, &sh.out[i]) {
                    let _ = tx.send(Ctl::Died(Part::Out(i), 0, explain(&e, what)));
                }
            });
            if let Ok(join) = join {
                self.outs[i] = Some(OutThread { stop, join, id: id.clone() });
            }
        }

        let want = mic.map(|d| d.id.clone()).unwrap_or_default();
        let running = self.audio.as_ref().is_some_and(|a| a.id == want && !a.join.is_finished());
        if !running {
            self.stop_audio();
            if let Some(mut core) = self.core.take() {
                let stop = Arc::new(AtomicBool::new(false));
                if let Ok(ev) = Event::new() {
                    let ev = Arc::new(ev);
                    self.gen += 1;
                    let (s2, e2, id2, tx, gen) = (stop.clone(), ev.clone(), want.clone(), self.tx.clone(), self.gen);
                    let join = std::thread::Builder::new().name("vv-audio".into()).spawn(move || {
                        let open = if id2.is_empty() { Ok(None) } else { Capture::open(&id2, false, period).map(Some) };
                        let r = open.and_then(|c| core.run(c, &e2, &s2));
                        if let Err(e) = r {
                            let _ = tx.send(Ctl::Died(Part::Mic, gen, explain(&e, "the microphone")));
                            // Keep the soundboard and the outputs alive until the next attempt.
                            let _ = core.run(None, &e2, &s2);
                        }
                        *core
                    });
                    if let Ok(join) = join {
                        self.audio = Some(AudioThread { stop, ev, join, id: want.clone() });
                    }
                }
                if self.audio.is_none() {
                    self.rebuild();
                }
            }
        }

        let far = mon.filter(|_| c.echo_cancel).map(|d| Ear::Device(d.id.clone()));
        self.listen(far, Part::System);
        let want = self.replay.is_some_and(|r| r.1.system) || self.rec_system;
        let heard = match self.sys_pid {
            _ if !want => None,
            0 if self.no_others < 2 => Some(Ear::Others),
            // Older Windows: the device the user listens to, whatever plays on it.
            0 => list.outputs.iter().find(|d| d.is_default && cable.as_ref().is_none_or(|c| c.render_id != d.id)).or(mon).map(|d| Ear::Device(d.id.clone())),
            p => Some(Ear::Program(p)),
        };
        self.listen(heard, Part::Heard);
        self.live();

        let old = self.sh.status.lock().map(|s| s.clone()).unwrap_or_default();
        let port = |d: Option<(&str, &str)>, old: &Port, missing: &str, retrying: bool| match d {
            Some((id, name)) => {
                let bad = retrying && old.health == Health::Error && old.id == id;
                Port { health: if bad { Health::Error } else { Health::Ok }, name: name.into(), id: id.into(), message: if bad { old.message.clone() } else { String::new() } }
            }
            None => Port { health: Health::Missing, message: missing.into(), ..Default::default() },
        };
        let r = self.retry.is_some();
        st.mic = port(mic.map(|d| (&*d.id, &*d.name)), &old.mic, "No microphone found. Plug one in and it will be picked up by itself.", r);
        st.cable = port(cable.as_ref().map(|c| (&*c.render_id, &*c.driver)), &old.cable, "No virtual microphone driver is installed.", r);
        st.monitor = port(mon.map(|d| (&*d.id, &*d.name)), &old.monitor, "No headphones or speakers found.", r);
        if let Some(c) = cable {
            st.mic_name = c.mic_name;
            st.driver = c.driver;
        }
        (self.set(st))();
    }

    /// Keep one capture of this PC's sound running, or none.
    fn listen(&mut self, want: Option<Ear>, part: Part) {
        let keep = part == Part::Heard;
        let cmd = |f| if keep { Cmd::Heard(f) } else { Cmd::System(f) };
        let slot = if keep { &mut self.heard } else { &mut self.sys };
        let id = want.as_ref().map(Ear::id);
        if slot.as_ref().map(|t| &t.id) == id.as_ref() && slot.as_ref().is_none_or(|t| !t.join.is_finished()) {
            return;
        }
        Self::end(slot.take());
        self.rt(cmd(None));
        let (Some(ear), Some(id)) = (want, id) else { return };
        let (mut p, q) = RingBuffer::<Frame>::new(16384);
        self.rt(cmd(Some(Box::new(if keep { Feed::steady(q) } else { Feed::new(q, 960) }))));
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, tx, notify) = (stop.clone(), self.tx.clone(), self.notify.clone());
        let join = std::thread::Builder::new().name("vv-listen".into()).spawn(move || {
            let cap = match &ear {
                Ear::Device(d) => Capture::open(d, true, None),
                Ear::Program(p) => Capture::open_process(*p, false),
                Ear::Others => Capture::open_process(std::process::id(), true),
            };
            let opened = cap.is_ok();
            let r = cap.and_then(|mut cap| {
                let _rt = stream::ProAudio::enter();
                let alive = if let Ear::Program(p) = ear { stream::Program::watch(p) } else { None };
                let mut n = 0u32;
                while !s2.load(Relaxed) {
                    cap.wait(200);
                    cap.read(|d, ch, n| {
                        for i in 0..n {
                            let f = d.map_or([0.0; 2], |d| if ch == 1 { [d[i]; 2] } else { [d[i * ch], d[i * ch + 1]] });
                            let _ = p.push(f);
                        }
                    })?;
                    n = n.wrapping_add(1);
                    if n % 64 == 0 && alive.as_ref().is_some_and(|a| a.ended()) {
                        // Nothing more will come from it, so listen to everything again.
                        let _ = tx.send(Ctl::SystemSource(0));
                        notify(Notice::Source);
                        return Ok(());
                    }
                }
                Ok(())
            });
            if let Err(e) = r {
                let _ = tx.send(Ctl::Died(part, !opened as u32, explain(&e, "The sound of this PC")));
            }
        });
        if let Ok(join) = join {
            let t = Some(OutThread { stop, join, id });
            *(if keep { &mut self.heard } else { &mut self.sys }) = t;
        }
    }

    fn set(&self, st: Status) -> impl Fn() + use<> {
        let changed = match self.sh.status.lock() {
            Ok(mut s) => {
                let c = *s != st;
                *s = st;
                c
            }
            Err(_) => false,
        };
        let n = self.notify.clone();
        move || {
            if changed {
                n(Notice::Status);
            }
        }
    }
}

/// Programs that are currently making or could make sound: (process id, name)
pub fn sound_programs() -> Vec<(u32, String)> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::CLSCTX_ALL;
    devices::com();
    let mut out: Vec<(u32, String)> = Vec::new();
    let names = process_names();
    let r = (|| -> windows::core::Result<()> {
        unsafe {
            let d = devices::enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
            let e = m.GetSessionEnumerator()?;
            for i in 0..e.GetCount()? {
                let s: IAudioSessionControl2 = e.GetSession(i)?.cast()?;
                let pid = s.GetProcessId().unwrap_or(0);
                if pid != 0 && pid != std::process::id() && !out.iter().any(|o| o.0 == pid) {
                    if let Some(n) = names.get(&pid) {
                        out.push((pid, n.trim_end_matches(".exe").to_string()));
                    }
                }
            }
        }
        Ok(())
    })();
    let _ = r;
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

pub fn process_names() -> HashMap<u32, String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut m = HashMap::new();
    unsafe {
        if let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(h, &mut e).is_ok();
            while ok {
                let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                m.insert(e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]));
                ok = Process32NextW(h, &mut e).is_ok();
            }
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
    }
    m
}
