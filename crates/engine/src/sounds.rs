//! Sound files: decoding on a worker thread, playback on the audio thread.
use crate::stream::Frame;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Arc, OnceLock};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::{probe::Hint, FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

pub const CHUNK: usize = 24_000; // half a second
pub const MAX_SECONDS: usize = 15 * 60;

type Block = Box<[[i16; 2]]>;

/// Grows while the decoder works, so playback starts with the first half
/// second and never waits for the whole file.
pub struct SoundBuf {
    chunks: Box<[OnceLock<Block>]>,
    pub ready: AtomicUsize,
    pub done: AtomicBool,
    pub cancel: AtomicBool,
}

impl SoundBuf {
    fn empty() -> Self {
        Self {
            chunks: (0..MAX_SECONDS * 2 + 1).map(|_| OnceLock::new()).collect(),
            ready: AtomicUsize::new(0),
            done: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        }
    }

    pub fn from_mono(x: &[f32]) -> Self {
        Self::from_frames(x.iter().map(|&s| [s, s]))
    }
    pub fn from_frames(x: impl Iterator<Item = Frame>) -> Self {
        let b = Self::empty();
        let mut w = Writer::new(&b);
        x.for_each(|f| w.push(f));
        w.finish();
        b
    }

    #[inline]
    fn get(&self, i: usize) -> Frame {
        match self.chunks[i / CHUNK].get() {
            Some(c) => c[i % CHUNK].map(|v| v as f32 / 32768.0),
            None => [0.0; 2],
        }
    }

    pub fn bytes(&self) -> usize {
        self.ready.load(Relaxed) * 4
    }
}

struct Writer<'a> {
    b: &'a SoundBuf,
    cur: Vec<[i16; 2]>,
    n: usize,
}
impl<'a> Writer<'a> {
    fn new(b: &'a SoundBuf) -> Self {
        Self { b, cur: Vec::with_capacity(CHUNK), n: 0 }
    }
    #[inline]
    fn push(&mut self, f: Frame) {
        self.cur.push(f.map(|v| (v * 32767.0).clamp(-32768.0, 32767.0) as i16));
        if self.cur.len() == CHUNK {
            self.flush();
        }
    }
    fn full(&self) -> bool {
        self.n >= self.b.chunks.len()
    }
    fn flush(&mut self) {
        if self.cur.is_empty() || self.full() {
            return;
        }
        let len = self.cur.len();
        let mut c = std::mem::replace(&mut self.cur, Vec::with_capacity(CHUNK));
        c.resize(CHUNK, [0; 2]);
        let _ = self.b.chunks[self.n].set(c.into_boxed_slice());
        self.n += 1;
        self.b.ready.fetch_add(len, Release);
    }
    fn finish(&mut self) {
        self.flush();
        self.b.done.store(true, Release);
    }
}

/// Windowed-sinc sample rate converter for decoded files.
struct Resampler {
    step: f64,
    pos: f64,
    hist: Vec<Frame>,
    table: Vec<[f32; 32]>,
}
impl Resampler {
    fn new(from: u32) -> Self {
        let step = from as f64 / 48_000.0;
        let cut = (1.0 / step).min(1.0) as f32 * 0.96;
        let table = (0..=512)
            .map(|p| {
                let f = p as f32 / 512.0;
                let mut k: [f32; 32] = std::array::from_fn(|i| {
                    let x = i as f32 - 15.0 - f;
                    let a = std::f32::consts::PI * x * cut;
                    let s = if a.abs() < 1e-6 { 1.0 } else { a.sin() / a };
                    let w = (std::f32::consts::PI * x / 32.5).cos().max(0.0);
                    s * w * w
                });
                let sum: f32 = k.iter().sum();
                k.iter_mut().for_each(|v| *v /= sum);
                k
            })
            .collect();
        Self { step, pos: 15.0, hist: vec![[0.0; 2]; 15], table }
    }
    fn run(&mut self, x: &[Frame], mut out: impl FnMut(Frame)) {
        self.hist.extend_from_slice(x);
        while (self.pos as usize) + 17 < self.hist.len() {
            let i = self.pos as usize;
            let k = &self.table[((self.pos - i as f64) * 512.0) as usize];
            let s = &self.hist[i - 15..i + 17];
            let mut o = [0f32; 2];
            for (a, b) in s.iter().zip(k) {
                o[0] += a[0] * b;
                o[1] += a[1] * b;
            }
            out(o);
            self.pos += self.step;
        }
        let used = (self.pos as usize).saturating_sub(15).min(self.hist.len());
        self.hist.drain(..used);
        self.pos -= used as f64;
    }
}

fn explain(e: &Error, path: &Path) -> String {
    let n = path.file_name().unwrap_or_default().to_string_lossy();
    match e {
        Error::Unsupported(_) => format!("\"{n}\" uses an audio format Vanta Voice can't play."),
        Error::IoError(_) => format!("\"{n}\" is damaged or not an audio file."),
        _ => format!("\"{n}\" couldn't be read. It may be damaged or not an audio file."),
    }
}

/// Decode a file to 48 kHz stereo, one block of frames at a time.
fn decode(path: &Path, from: f64, mut sink: impl FnMut(&[Frame], u32) -> bool) -> Result<(), String> {
    let f = File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("\"{}\" has been moved or deleted.", path.file_name().unwrap_or_default().to_string_lossy()),
        _ => format!("\"{}\" can't be opened: {e}", path.file_name().unwrap_or_default().to_string_lossy()),
    })?;
    let mss = MediaSourceStream::new(Box::new(f), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let mut fmt = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| explain(&e, path))?;
    let none = || format!("\"{}\" has no sound in it.", path.file_name().unwrap_or_default().to_string_lossy());
    let track = fmt.default_track(TrackType::Audio).ok_or_else(none)?;
    let id = track.id;
    let par = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(none)?.clone();
    // Jump there, or when the file has no way to do that, read up to it.
    let mut skip = from;
    if from > 0.0 {
        let to = Time::try_from_secs_f64(from).map(|time| fmt.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(id) }));
        if matches!(to, Some(Ok(_))) {
            skip = 0.0;
        }
    }
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(&par, &AudioDecoderOptions::default())
        .map_err(|e| explain(&e, path))?;
    let (mut buf, mut frames, mut any) = (Vec::<f32>::new(), Vec::<Frame>::new(), false);
    loop {
        let pkt = match fmt.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A file cut off at the end still plays up to there.
            Err(_) if any => break,
            Err(e) => return Err(explain(&e, path)),
        };
        if pkt.track_id != id {
            continue;
        }
        match dec.decode(&pkt) {
            Ok(a) => {
                let (rate, ch) = (a.spec().rate(), a.spec().channels().count().max(1));
                buf.resize(a.samples_interleaved(), 0.0);
                a.copy_to_slice_interleaved(&mut buf);
                frames.clear();
                frames.extend(buf.chunks_exact(ch).map(|c| match ch {
                    1 => [c[0], c[0]],
                    2 => [c[0], c[1]],
                    // Surround: add centre and rears to the front pair.
                    _ => {
                        let c3 = c[2] * 0.7;
                        let (l, r) = if ch >= 6 { (c[4] * 0.5, c[5] * 0.5) } else { (0.0, 0.0) };
                        [(c[0] + c3 + l) * 0.6, (c[1] + c3 + r) * 0.6]
                    }
                }));
                any = any || !frames.is_empty();
                if skip > 0.0 {
                    skip -= frames.len() as f64 / rate.max(1) as f64;
                    continue;
                }
                if !sink(&frames, rate) {
                    return Ok(());
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) if !any => return Err(explain(&e, path)),
            Err(_) => break,
        }
    }
    if any { Ok(()) } else { Err(none()) }
}

fn into48(path: &Path, from: f64, mut out: impl FnMut(Frame) -> bool) -> Result<(), String> {
    let mut rs: Option<(u32, Resampler)> = None;
    let mut go = true;
    decode(path, from, |f, rate| {
        if rate == 48_000 {
            f.iter().for_each(|&s| go &= out(s));
        } else {
            if rs.as_ref().map(|r| r.0) != Some(rate) {
                rs = Some((rate, Resampler::new(rate)));
            }
            if let Some((_, r)) = rs.as_mut() {
                r.run(f, |s| go &= out(s));
            }
        }
        go
    })?;
    if let Some((_, r)) = rs.as_mut() {
        r.run(&[[0.0; 2]; 20], |s| {
            out(s);
        });
    }
    Ok(())
}

/// Start decoding in the background. The error callback runs on that thread.
pub fn load(path: &Path, on_error: impl FnOnce(String) + Send + 'static) -> Arc<SoundBuf> {
    load_at(path, 0.0, on_error)
}

/// The same from a place inside the file, at most `MAX_SECONDS` of it.
pub fn load_at(path: &Path, from: f64, on_error: impl FnOnce(String) + Send + 'static) -> Arc<SoundBuf> {
    let b = Arc::new(SoundBuf::empty());
    let (b2, p) = (b.clone(), path.to_owned());
    let r = std::thread::Builder::new().name("vv-decode".into()).spawn(move || {
        let mut w = Writer::new(&b2);
        let r = into48(&p, from, |f| {
            w.push(f);
            !w.full() && !(w.cur.is_empty() && b2.cancel.load(Relaxed))
        });
        w.finish();
        if let Err(e) = r {
            on_error(e);
        }
    });
    if r.is_err() {
        b.done.store(true, Release);
    }
    b
}

pub struct Probe {
    pub seconds: f32,
    /// 0..255 loudness over the length of the sound
    pub peaks: Vec<u8>,
    pub gain_db: f32,
}

/// Read a file once when it is added: length, waveform, and the gain that
/// brings it to a common loudness. Also proves the file is playable.
pub fn probe(path: &Path) -> Result<Probe, String> {
    scan(path, MAX_SECONDS * 48_000)
}

/// The same for recordings, which can be of any length.
pub fn probe_any(path: &Path) -> Result<Probe, String> {
    scan(path, usize::MAX)
}

fn scan(path: &Path, max: usize) -> Result<Probe, String> {
    let mut mins: Vec<f32> = Vec::new();
    let (mut n, mut pk, mut e, mut loud, mut cnt) = (0usize, 0f32, 0f64, 0f64, 0usize);
    let mut be = 0f64;
    into48(path, 0.0, |f| {
        let a = f[0].abs().max(f[1].abs());
        pk = pk.max(a);
        be += ((f[0] * f[0] + f[1] * f[1]) * 0.5) as f64;
        n += 1;
        if n % 480 == 0 {
            mins.push(pk);
            pk = 0.0;
            e += be;
            // Loudness only counts the parts where something plays.
            if be / 480.0 > 1e-5 {
                loud += be / 480.0;
                cnt += 1;
            }
            be = 0.0;
        }
        n < max
    })?;
    if n < 480 {
        return Err("That sound is too short to play.".into());
    }
    if n >= max {
        return Err("Sounds can be up to 15 minutes long. Crop it first.".into());
    }
    const W: usize = 160;
    let peaks = (0..W)
        .map(|i| {
            let a = i * mins.len() / W;
            let b = ((i + 1) * mins.len() / W).max(a + 1).min(mins.len());
            let m = mins.get(a..b).map_or(0.0, |s| s.iter().cloned().fold(0f32, f32::max));
            (m.min(1.0).powf(0.7) * 255.0) as u8
        })
        .collect();
    let rms = if cnt > 0 { 10.0 * (loud / cnt as f64).log10() } else { -20.0 };
    Ok(Probe { seconds: n as f32 / 48_000.0, peaks, gain_db: (-19.0 - rms as f32).clamp(-14.0, 14.0) })
}

/// One sound that is playing right now. Lives on the audio thread.
pub struct Player {
    pub key: u64,
    pub buf: Arc<SoundBuf>,
    pub pos: usize,
    pub gain: f32,
    cur: f32,
    pub looped: bool,
    pub to_mic: bool,
    pub paused: bool,
    pub stopping: bool,
    env: f32,
}

impl Player {
    pub fn new(key: u64, buf: Arc<SoundBuf>, gain: f32, looped: bool, to_mic: bool) -> Self {
        Self { key, buf, pos: 0, gain, cur: gain, looped, to_mic, paused: false, stopping: false, env: 1.0 }
    }

    /// Start softly after a jump.
    pub fn fade_in(&mut self) {
        self.env = 0.0;
    }

    /// Adds to the mix; false once finished.
    pub fn mix(&mut self, mic: &mut [Frame], mon: &mut [Frame], own: &mut [Frame]) -> bool {
        let private = self.key <= crate::APP_KEYS && !self.to_mic;
        let silent = self.paused || self.stopping;
        if silent && self.env <= 0.0 {
            return !self.stopping;
        }
        let mut ready = self.buf.ready.load(Acquire);
        for i in 0..mon.len() {
            if self.pos >= ready {
                let done = self.buf.done.load(Acquire);
                ready = self.buf.ready.load(Acquire);
                if self.pos >= ready {
                    if !done {
                        return true; // the decoder is a moment behind
                    }
                    if !self.looped || ready == 0 {
                        return false;
                    }
                    self.pos = 0;
                }
            }
            self.env = (self.env + if silent { -1.0 } else { 1.0 } / 240.0).clamp(0.0, 1.0);
            self.cur += (self.gain - self.cur) * 0.002;
            let g = self.cur * self.env;
            let f = self.buf.get(self.pos);
            self.pos += 1;
            for c in 0..2 {
                if private {
                    own[i][c] += f[c] * g;
                    continue;
                }
                mon[i][c] += f[c] * g;
                if self.to_mic {
                    mic[i][c] += f[c] * g;
                }
            }
            if silent && self.env <= 0.0 {
                return !self.stopping;
            }
        }
        true
    }
}

/// Save a copy of any playable file in another format.
pub fn convert(from: &Path, to: &Path, fmt: crate::encode::Format, kbps: u32) -> Result<(), String> {
    crop(from, to, fmt, kbps, 0.0, f64::INFINITY)
}

/// Save only the part between two times, given in seconds.
pub fn crop(from: &Path, to: &Path, fmt: crate::encode::Format, kbps: u32, start: f64, end: f64) -> Result<(), String> {
    const FADE: usize = 144; // 3 ms, so that a cut never clicks
    let (a, b) = ((start.max(0.0) * 48_000.0) as usize, (end * 48_000.0) as usize);
    let mut n = 0usize;
    let mut e = crate::encode::Encoder::create(to, fmt, kbps)?;
    let mut buf: Vec<Frame> = Vec::with_capacity(9600);
    let mut failed = None;
    into48(from, 0.0, |f| {
        let i = n;
        n += 1;
        if i < a || i >= b {
            return i < b;
        }
        let near = (if a > 0 { i - a } else { FADE }).min(b - 1 - i).min(FADE);
        let g = near as f32 / FADE as f32;
        buf.push(f.map(|v| v * g));
        if buf.len() == 9600 {
            failed = e.write(&buf).err();
            buf.clear();
        }
        failed.is_none()
    })?;
    if let Some(m) = failed {
        return Err(m);
    }
    e.write(&buf)?;
    e.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::{Encoder, Format};

    /// Ten seconds in which every second has its own loudness, so a frame tells
    /// where it came from.
    fn stairs(dir: &Path, f: Format) -> std::path::PathBuf {
        let p = dir.join(format!("stairs.{}", f.ext()));
        let mut e = Encoder::create(&p, f, 320).unwrap();
        let x: Vec<Frame> = (0..480_000).map(|i| [((i / 48_000 + 1) as f32 * 0.08) * (i as f32 * 0.0654).sin(); 2]).collect();
        e.write(&x).unwrap();
        e.finish().unwrap();
        p
    }
    fn peak(d: &[Frame]) -> f32 {
        d.iter().fold(0f32, |a, f| a.max(f[0].abs()))
    }
    fn read(p: &Path, from: f64) -> Vec<Frame> {
        let mut v = Vec::new();
        into48(p, from, |f| {
            v.push(f);
            true
        })
        .unwrap();
        v
    }

    #[test]
    fn cropping_and_skipping_land_in_the_right_place() {
        let dir = std::env::temp_dir().join(format!("vv-crop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in [Format::Wav, Format::Flac, Format::Mp3, Format::M4a] {
            let p = stairs(&dir, f);
            let to = dir.join(format!("cut.{}", f.ext()));
            crop(&p, &to, f, 320, 2.0, 5.5).unwrap();
            let d = read(&to, 0.0);
            let s = d.len() as f32 / 48_000.0;
            assert!((s - 3.5).abs() < 0.12, "{}: {s} s", f.ext());
            // The third, fourth and fifth second
            for (at, want) in [(0.5, 0.24), (1.5, 0.32), (2.5, 0.40)] {
                let i = (at * 48_000.0) as usize;
                let v = peak(&d[i - 4000..i + 4000]);
                assert!((v - want).abs() < 0.02, "{} at {at}: {v}", f.ext());
            }
            // Playing from the seventh second
            let d = read(&p, 6.3);
            let v = peak(&d[2000..20_000]);
            assert!((v - 0.56).abs() < 0.03, "{} from 6.3: {v}", f.ext());
            let s = d.len() as f32 / 48_000.0;
            assert!((s - 3.7).abs() < 0.2, "{} rest: {s}", f.ext());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
