//! Instant replay and recordings. This thread exists only while one of them is
//! in use; otherwise no buffer is held and nothing is captured.
use crate::encode::{Encoder, Format};
use crate::stream::{Event, Frame};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// raw microphone, processed voice, soundboard L/R, system L/R
pub type TapeFrame = [f32; 6];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sources {
    pub mic: bool,
    pub voice: bool,
    pub sounds: bool,
    pub system: bool,
}
impl Default for Sources {
    fn default() -> Self {
        Self { mic: false, voice: false, sounds: true, system: true }
    }
}

#[derive(Default)]
pub struct TapeState {
    pub replay_frames: AtomicU64,
    pub rec_frames: AtomicU64,
    pub rec_peak: AtomicU32,
    pub recording: AtomicBool,
    pub paused: AtomicBool,
    /// The monitor plays into the same device that system audio is taken from
    pub mon_in_system: AtomicBool,
    pub voice_in_system: AtomicBool,
    pub lost: AtomicU32,
}

pub type Reply = Box<dyn FnOnce(Result<PathBuf, String>) + Send>;

pub enum TapeCmd {
    Replay(Option<(u32, Sources)>),
    Save { path: PathBuf, fmt: Format, kbps: u32, seconds: u32, reply: Reply },
    Snapshot(Box<dyn FnOnce(Vec<Frame>) + Send>),
    Start { path: PathBuf, fmt: Format, kbps: u32, src: Sources, reply: Reply },
    Pause(bool),
    Stop(Reply),
    Quit,
}

pub struct Tape {
    tx: Sender<TapeCmd>,
    ev: Arc<Event>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Tape {
    pub fn spawn(st: Arc<TapeState>, on_error: Arc<dyn Fn(String) + Send + Sync>) -> std::io::Result<(Self, Producer<TapeFrame>, Arc<Event>)> {
        let (p, c) = RingBuffer::new(48_000 * 2);
        let ev = Arc::new(Event::new().map_err(|e| std::io::Error::other(e.message()))?);
        let (tx, rx) = channel();
        let e2 = ev.clone();
        let join = std::thread::Builder::new().name("vv-tape".into()).spawn(move || run(c, rx, e2, st, on_error))?;
        Ok((Self { tx, ev: ev.clone(), join: Some(join) }, p, ev))
    }
    pub fn send(&self, c: TapeCmd) {
        let _ = self.tx.send(c);
        self.ev.set();
    }
}
impl Drop for Tape {
    fn drop(&mut self) {
        self.send(TapeCmd::Quit);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn mix(f: &TapeFrame, s: &Sources, mon: bool, voice_heard: bool) -> Frame {
    let mut o = [0f32; 2];
    if s.mic {
        o = o.map(|v| v + f[0]);
    }
    // System audio already contains whatever the monitor plays: never add it twice.
    if s.voice && !(s.system && voice_heard) {
        o = o.map(|v| v + f[1]);
    }
    if s.sounds && !(s.system && mon) {
        o = [o[0] + f[2], o[1] + f[3]];
    }
    if s.system {
        o = [o[0] + f[4], o[1] + f[5]];
    }
    o
}

/// Bring a quiet take up to a normal loudness. Games and calls are often turned
/// down in Windows, which would make the saved file hard to hear.
pub fn louder(d: &mut [Frame]) {
    let l: Vec<f32> = d.chunks(4800).map(|c| c.iter().map(|f| (f[0] * f[0] + f[1] * f[1]) * 0.5).sum::<f32>() / c.len() as f32).collect();
    let top = l.iter().fold(0f32, |a, &b| a.max(b));
    if top < 1e-7 {
        return; // silence stays silence
    }
    // Pauses do not count, only the parts where something can be heard.
    let (n, sum) = l.iter().filter(|v| **v > top * 0.01).fold((0, 0f32), |(n, s), v| (n + 1, s + v));
    let g = (0.126 / (sum / n as f32).sqrt()).clamp(1.0, 5.0);
    if g > 1.05 {
        let mut lim = vv_dsp::dynamics::Limiter::default();
        d.iter_mut().for_each(|f| *f = lim.tick2(f.map(|v| v * g)));
    }
}

struct Ring {
    buf: Vec<[i16; 2]>,
    cap: usize,
    at: usize,
    src: Sources,
}
impl Ring {
    fn push(&mut self, f: Frame) {
        let v = f.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16);
        if self.buf.len() < self.cap {
            self.buf.push(v);
        } else {
            self.buf[self.at] = v;
            self.at = (self.at + 1) % self.cap;
        }
    }
    fn last(&self, n: usize) -> Vec<Frame> {
        let skip = self.buf.len().saturating_sub(n);
        let (a, b) = self.buf.split_at(self.at.min(self.buf.len()));
        b.iter().chain(a).skip(skip).map(|f| f.map(|v| v as f32 / 32768.0)).collect()
    }
}

fn run(mut c: Consumer<TapeFrame>, rx: Receiver<TapeCmd>, ev: Arc<Event>, st: Arc<TapeState>, on_error: Arc<dyn Fn(String) + Send + Sync>) {
    let mut ring: Option<Ring> = None;
    let mut rec: Option<(Encoder, Sources, PathBuf)> = None;
    let mut paused = false;
    let mut lim = vv_dsp::dynamics::Limiter::default();
    let mut lim2 = vv_dsp::dynamics::Limiter::default();
    let mut out: Vec<Frame> = Vec::with_capacity(48_000);
    let finish = |rec: &mut Option<(Encoder, Sources, PathBuf)>, st: &TapeState| -> Result<PathBuf, String> {
        st.recording.store(false, Relaxed);
        st.paused.store(false, Relaxed);
        match rec.take() {
            Some((e, _, p)) => e.finish().map(|_| p),
            None => Err("Nothing is being recorded.".into()),
        }
    };
    loop {
        // The audio thread wakes us five times a second while it has data.
        ev.wait(u32::MAX);
        let (mon, heard) = (st.mon_in_system.load(Relaxed), st.voice_in_system.load(Relaxed));
        let n = c.slots();
        if let Ok(chunk) = c.read_chunk(n) {
            out.clear();
            for f in chunk {
                if let Some(r) = &mut ring {
                    let m = mix(&f, &r.src, mon, heard);
                    r.push(lim.tick2(m));
                }
                if let (Some((_, s, _)), false) = (&rec, paused) {
                    out.push(lim2.tick2(mix(&f, s, mon, heard)));
                }
            }
        }
        if let Some(r) = &ring {
            st.replay_frames.store(r.buf.len() as u64, Relaxed);
        }
        if !out.is_empty() {
            let pk = out.iter().flatten().fold(0f32, |a, b| a.max(b.abs()));
            st.rec_peak.store(pk.to_bits(), Relaxed);
            if let Some((e, _, _)) = &mut rec {
                match e.write(&out) {
                    Ok(()) => {
                        st.rec_frames.fetch_add(out.len() as u64, Relaxed);
                    }
                    Err(m) => {
                        let _ = finish(&mut rec, &st);
                        on_error(m);
                    }
                }
            }
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                TapeCmd::Replay(None) => {
                    ring = None;
                    st.replay_frames.store(0, Relaxed);
                }
                TapeCmd::Replay(Some((sec, src))) => {
                    let cap = sec.clamp(5, 600) as usize * 48_000;
                    let old = ring.take();
                    let mut r = Ring { buf: Vec::new(), cap, at: 0, src };
                    // Changing the length keeps what is already there.
                    if let Some(o) = old.filter(|o| o.src == src) {
                        o.last(cap).into_iter().for_each(|f| r.push(f));
                    }
                    r.buf.reserve_exact(cap - r.buf.len());
                    ring = Some(r);
                }
                TapeCmd::Save { path, fmt, kbps, seconds, reply } => {
                    let mut d = ring.as_ref().map(|r| r.last(seconds as usize * 48_000)).unwrap_or_default();
                    if d.len() < 4800 {
                        reply(Err("Instant replay only just started. Try again in a moment.".into()));
                        continue;
                    }
                    // Encoding happens elsewhere so the buffer keeps rolling meanwhile.
                    let _ = std::thread::Builder::new().name("vv-save".into()).spawn(move || {
                        louder(&mut d);
                        let r = Encoder::create(&path, fmt, kbps).and_then(|mut e| {
                            e.write(&d)?;
                            e.finish()
                        });
                        reply(r.map(|_| path));
                    });
                }
                TapeCmd::Snapshot(f) => f(ring.as_ref().map(|r| r.last(usize::MAX)).unwrap_or_default()),
                TapeCmd::Start { path, fmt, kbps, src, reply } => {
                    if rec.is_some() {
                        reply(Err("A recording is already running.".into()));
                        continue;
                    }
                    match Encoder::create(&path, fmt, kbps) {
                        Ok(e) => {
                            rec = Some((e, src, path.clone()));
                            paused = false;
                            st.rec_frames.store(0, Relaxed);
                            st.paused.store(false, Relaxed);
                            st.recording.store(true, Relaxed);
                            reply(Ok(path));
                        }
                        Err(m) => reply(Err(m)),
                    }
                }
                TapeCmd::Pause(p) => {
                    paused = p;
                    st.paused.store(p && rec.is_some(), Relaxed);
                }
                TapeCmd::Stop(reply) => reply(finish(&mut rec, &st)),
                TapeCmd::Quit => {
                    if rec.is_some() {
                        let _ = finish(&mut rec, &st);
                    }
                    st.replay_frames.store(0, Relaxed);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_takes_get_louder_and_loud_ones_stay() {
        let tone = |a: f32| -> Vec<Frame> { (0..96_000).map(|i| [a * (i as f32 * 0.05).sin(); 2]).collect() };
        let peak = |d: &[Frame]| d.iter().flatten().fold(0f32, |a, b| a.max(b.abs()));
        let mut d = tone(0.02);
        louder(&mut d);
        assert!((0.09..0.11).contains(&peak(&d)), "{}", peak(&d));
        let mut d = tone(0.7);
        louder(&mut d);
        assert_eq!(d, tone(0.7));
        let mut d = vec![[0.0; 2]; 9600];
        louder(&mut d);
        assert_eq!(peak(&d), 0.0);
    }

    #[test]
    fn a_replay_holds_what_you_hear_and_not_you() {
        let s = Sources::default();
        // microphone, own voice, soundboard, everything else
        assert_eq!(mix(&[0.5, 0.4, 0.1, 0.1, 0.2, 0.2], &s, false, false), [0.1 + 0.2, 0.1 + 0.2]);
    }

    #[test]
    fn the_ring_keeps_the_newest_part_in_order() {
        let mut r = Ring { buf: Vec::new(), cap: 100, at: 0, src: Sources::default() };
        (0..250).for_each(|i| r.push([i as f32 / 1000.0; 2]));
        let l = r.last(30);
        assert_eq!(l.len(), 30);
        assert!((l[0][0] - 0.22).abs() < 1e-3 && (l[29][0] - 0.249).abs() < 1e-3);
    }
}
