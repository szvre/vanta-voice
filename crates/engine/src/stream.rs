use crate::devices::{com, open, wide};
use rtrb::Consumer;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::*;

pub const SR: u32 = 48_000;
pub type Frame = [f32; 2];

pub struct Event(pub HANDLE);
unsafe impl Send for Event {}
unsafe impl Sync for Event {}
impl Event {
    pub fn new() -> Result<Self> {
        unsafe { Ok(Self(CreateEventW(None, false, false, PCWSTR::null())?)) }
    }
    pub fn set(&self) {
        unsafe {
            let _ = SetEvent(self.0);
        }
    }
    pub fn wait(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// A little more important than other programs, for work the sound waits for
pub fn hurry() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

/// Real-time scheduling for the calling thread, released on drop.
pub struct ProAudio(Option<HANDLE>);
impl ProAudio {
    pub fn enter() -> Self {
        let mut i = 0;
        unsafe { Self(AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut i).ok()) }
    }
}
impl Drop for ProAudio {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            unsafe {
                let _ = AvRevertMmThreadCharacteristics(h);
            }
        }
    }
}

/// Tells when a program has closed.
pub struct Program(HANDLE);
unsafe impl Send for Program {}
impl Program {
    pub fn watch(pid: u32) -> Option<Self> {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok().map(Self) }
    }
    pub fn ended(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}
impl Drop for Program {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Opened {
    client: IAudioClient,
    channels: usize,
    period: usize,
    buffer: usize,
    event: Event,
}

fn float_format(ch: u16) -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 3,
        nChannels: ch,
        nSamplesPerSec: SR,
        nAvgBytesPerSec: SR * 4 * ch as u32,
        nBlockAlign: 4 * ch,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

/// `period` asks for a shorter device period than the usual 10 ms where the driver allows it.
///
/// `spare` is how long the device keeps sound for us while this PC is too busy
/// to collect it, in 100 ns. It adds no delay.
fn start(dev: &IMMDevice, loopback: bool, period: Option<u32>, spare: i64) -> Result<Opened> {
    unsafe {
        let mut client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let event = Event::new()?;
        let mix = client.GetMixFormat()?;
        let (rate, ch, bits) = ((*mix).nSamplesPerSec, (*mix).nChannels as usize, (*mix).wBitsPerSample);
        let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        if loopback {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        let mut done = None;
        if rate == SR && bits == 32 {
            if let (Some(want), false, Ok(c3)) = (period, loopback, client.cast::<IAudioClient3>()) {
                let (mut d, mut f, mut lo, mut hi) = (0, 0, 0, 0);
                if c3.GetSharedModeEnginePeriod(mix, &mut d, &mut f, &mut lo, &mut hi).is_ok() && f > 0 && lo < d {
                    let p = want.div_ceil(f).max(1) * f;
                    let p = p.clamp(lo, hi);
                    if c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, p, mix, None).is_ok() {
                        done = Some((ch, p as usize));
                    } else {
                        client = dev.Activate(CLSCTX_ALL, None)?;
                    }
                }
            }
            if done.is_none() {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, spare, 0, mix, None)?;
                done = Some((ch, 480));
            }
        }
        CoTaskMemFree(Some(mix as _));
        let (channels, mut per) = match done {
            Some(v) => v,
            None => {
                // Any other device format: Windows' own high quality converter.
                let f = float_format(2);
                let extra = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags | extra, spare, 0, &f, None)?;
                (2, 480)
            }
        };
        if period.is_none() || per == 480 {
            let mut d = 0;
            if client.GetDevicePeriod(Some(&mut d), None).is_ok() && d > 0 {
                per = (d as u64 * SR as u64 / 10_000_000) as usize;
            }
        }
        client.SetEventHandle(event.0)?;
        let buffer = client.GetBufferSize()? as usize;
        Ok(Opened { client, channels, period: per.max(48), buffer, event })
    }
}

pub struct Capture {
    o: Opened,
    cap: IAudioCaptureClient,
}
unsafe impl Send for Capture {}

impl Capture {
    pub fn open(id: &str, loopback: bool, period: Option<u32>) -> Result<Self> {
        com();
        let o = start(&open(id)?, loopback, period, 1_500_000)?;
        Self::go(o)
    }

    fn go(o: Opened) -> Result<Self> {
        unsafe {
            let cap: IAudioCaptureClient = o.client.GetService()?;
            o.client.Start()?;
            Ok(Self { o, cap })
        }
    }

    /// The sound of one program and its child processes, or with `except` the
    /// sound of every other program, whichever device it plays on.
    pub fn open_process(pid: u32, except: bool) -> Result<Self> {
        com();
        let client = process_client(pid, except)?;
        unsafe {
            let f = float_format(2);
            let event = Event::new()?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                200_000,
                0,
                &f,
                None,
            )?;
            client.SetEventHandle(event.0)?;
            Self::go(Opened { client, channels: 2, period: 480, buffer: 0, event })
        }
    }

    pub fn period(&self) -> usize {
        self.o.period
    }

    pub fn wait(&self, ms: u32) -> bool {
        self.o.event.wait(ms)
    }

    /// Hands over every waiting packet as interleaved samples. `None` means silence.
    pub fn read(&mut self, mut f: impl FnMut(Option<&[f32]>, usize, usize)) -> Result<()> {
        unsafe {
            loop {
                if self.cap.GetNextPacketSize()? == 0 {
                    return Ok(());
                }
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0u32, 0u32);
                self.cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let ch = self.o.channels;
                if n > 0 {
                    if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                        f(None, ch, n as usize);
                    } else {
                        f(Some(std::slice::from_raw_parts(p as *const f32, n as usize * ch)), ch, n as usize);
                    }
                }
                self.cap.ReleaseBuffer(n)?;
            }
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.o.client.Stop();
        }
    }
}

#[windows::core::implement(IActivateAudioInterfaceCompletionHandler, windows::Win32::System::Com::IAgileObject)]
struct Done(Arc<Event>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        self.0.set();
        Ok(())
    }
}
impl windows::Win32::System::Com::IAgileObject_Impl for Done_Impl {}

fn process_client(pid: u32, except: bool) -> Result<IAudioClient> {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    unsafe {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: if except { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
                },
            },
        };
        // A VT_BLOB PROPVARIANT that points at our own struct, so it must not be freed.
        let mut pv = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        let raw = &mut *pv as *mut PROPVARIANT as *mut u8;
        *(raw as *mut u16) = 65;
        *(raw.add(8) as *mut u32) = std::mem::size_of_val(&params) as u32;
        *(raw.add(16) as *mut *mut AUDIOCLIENT_ACTIVATION_PARAMS) = &mut params;
        let ev = Arc::new(Event::new()?);
        let h: IActivateAudioInterfaceCompletionHandler = Done(ev.clone()).into();
        let path = wide("VAD\\Process_Loopback");
        let op = ActivateAudioInterfaceAsync(PCWSTR(path.as_ptr()), &IAudioClient::IID, Some(&*pv as *const PROPVARIANT), &h)?;
        if !ev.wait(3000) {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let mut hr = windows::core::HRESULT(0);
        let mut unk = None;
        op.GetActivateResult(&mut hr, &mut unk)?;
        hr.ok()?;
        unk.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?.cast()
    }
}

const TAPS: usize = 32;
const PHASES: usize = 512;

/// Windowed sinc: flat to 20 kHz between two samples as well as on them, where
/// a simple curve through four points makes everything above 8 kHz duller.
fn table() -> &'static [[f32; TAPS]] {
    static T: std::sync::OnceLock<Vec<[f32; TAPS]>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        (0..=PHASES)
            .map(|p| {
                let f = p as f64 / PHASES as f64;
                let k: [f64; TAPS] = std::array::from_fn(|i| {
                    let x = i as f64 - 15.0 - f;
                    let a = std::f64::consts::PI * x;
                    let w = (a / 32.5).cos().max(0.0);
                    if a.abs() < 1e-9 { 1.0 } else { a.sin() / a * w * w }
                });
                let sum: f64 = k.iter().sum();
                k.map(|v| (v / sum) as f32)
            })
            .collect()
    })
}

/// Reads a ring that is filled by another clock. Two sound devices never run at
/// exactly the same speed, so the read speed is trimmed by a few parts per
/// thousand at most to keep the ring at its target level. Without this every
/// voice changer crackles after a few minutes.
pub struct Feed {
    c: Consumer<Frame>,
    /// The newest samples twice in a row, so any window of them is one slice
    h: [Frame; TAPS * 2],
    at: usize,
    table: &'static [[f32; TAPS]],
    /// How strongly the speed follows the fill level
    pull: f32,
    frac: f32,
    avg: f32,
    pub target: f32,
    running: bool,
    gain: f32,
    pub underruns: u32,
    pub ratio: f32,
}

impl Feed {
    pub fn new(c: Consumer<Frame>, target: usize) -> Self {
        Self { c, h: [[0.0; 2]; TAPS * 2], at: 0, table: table(), pull: 1e-5, frac: 0.0, avg: target as f32, target: target as f32, running: false, gain: 0.0, underruns: 0, ratio: 1.0 }
    }

    /// For recordings, where a steady pitch matters and a delay does not.
    pub fn steady(c: Consumer<Frame>) -> Self {
        Self { pull: 2e-6, ..Self::new(c, 3840) }
    }

    #[inline]
    fn push(&mut self, f: Frame) {
        self.h[self.at] = f;
        self.h[self.at + TAPS] = f;
        self.at = (self.at + 1) % TAPS;
    }

    pub fn alive(&self) -> bool {
        !self.c.is_abandoned()
    }

    pub fn fill(&mut self, out: &mut [Frame]) {
        let have = self.c.slots() as f32;
        if !self.running {
            if have < self.target {
                out.fill([0.0; 2]);
                return;
            }
            self.running = true;
            self.gain = 0.0;
            self.avg = have;
        }
        if have > self.target * 3.0 + 2400.0 {
            // Far behind, for example after sleep: jump back to the target.
            let drop = (have - self.target) as usize;
            if let Ok(c) = self.c.read_chunk(drop) {
                c.commit_all();
            }
            self.avg = self.target;
            self.gain = 0.0;
        }
        self.avg += (have - self.avg) * 0.02;
        self.ratio = 1.0 + ((self.avg - self.target) * self.pull).clamp(-0.004, 0.004);
        for o in out.iter_mut() {
            self.frac += self.ratio;
            while self.frac >= 1.0 {
                match self.c.pop() {
                    Ok(f) => {
                        self.push(f);
                        self.frac -= 1.0;
                    }
                    Err(_) => {
                        if self.running {
                            self.running = false;
                            self.underruns += 1;
                            // Late once means late again while the game runs: leave 5 ms more
                            // room from now on, so a busy PC is heard once or twice, not for minutes.
                            self.target = (self.target + 240.0).min(3840.0);
                        }
                        self.push(self.h[self.at + TAPS - 1].map(|v| v * 0.97));
                        self.frac -= 1.0;
                    }
                }
            }
            self.gain = (self.gain + if self.running { 1.0 / 240.0 } else { -1.0 / 96.0 }).clamp(0.0, 1.0);
            let p = self.frac * PHASES as f32;
            let (k, t) = (p as usize, p.fract());
            let (a, b) = (&self.table[k.min(PHASES - 1)], &self.table[k.min(PHASES - 1) + 1]);
            let mut s = [0f32; 2];
            for (x, (a, b)) in self.h[self.at..self.at + TAPS].iter().zip(a.iter().zip(b)) {
                let w = a + (b - a) * t;
                s[0] += x[0] * w;
                s[1] += x[1] * w;
            }
            *o = s.map(|v| v * self.gain);
        }
    }
}

#[derive(Default)]
pub struct RenderStats {
    pub underruns: AtomicU32,
    pub period: AtomicU32,
    pub queued: AtomicU32,
    pub failed: AtomicBool,
}

/// Windows turns every other program down by 80 % while a call is on. For the
/// virtual microphone that would be the call itself going quiet.
fn never_duck(c: &IAudioClient) {
    unsafe {
        if let Ok(s) = c.GetService::<IAudioSessionControl>().and_then(|s| s.cast::<IAudioSessionControl2>()) {
            let _ = s.SetDuckingPreference(true);
        }
    }
}

/// Runs one playback device until `stop` is set or the device disappears.
pub fn render_loop(id: &str, period: Option<u32>, slack: usize, src_block: usize, c: Consumer<Frame>, stop: &AtomicBool, st: &RenderStats) -> Result<()> {
    com();
    let o = start(&open(id)?, false, period, 0)?;
    never_duck(&o.client);
    let r: IAudioRenderClient = unsafe { o.client.GetService()? };
    let _rt = ProAudio::enter();
    st.period.store(o.period as u32, Relaxed);
    let mut feed = Feed::new(c, o.period + src_block / 2 + slack);
    let keep = (o.period * 2).min(o.buffer);
    let mut tmp = vec![[0f32; 2]; o.buffer];
    let ch = o.channels;
    unsafe {
        let write = |tmp: &[Frame]| -> Result<()> {
            let n = tmp.len();
            let p = r.GetBuffer(n as u32)? as *mut f32;
            let s = std::slice::from_raw_parts_mut(p, n * ch);
            if ch == 1 {
                s.iter_mut().zip(tmp).for_each(|(o, f)| *o = (f[0] + f[1]) * 0.5);
            } else {
                for (o, f) in s.chunks_mut(ch).zip(tmp) {
                    o[0] = f[0];
                    o[1] = f[1];
                    o[2..].fill(0.0);
                }
            }
            r.ReleaseBuffer(n as u32, 0)
        };
        write(&tmp[..keep])?;
        o.client.Start()?;
        while !stop.load(Relaxed) && feed.alive() {
            if !o.event.wait(200) {
                // Reports device removal even when no more events arrive.
                o.client.GetCurrentPadding()?;
                continue;
            }
            let pad = o.client.GetCurrentPadding()? as usize;
            let n = keep.saturating_sub(pad);
            if n > 0 {
                feed.fill(&mut tmp[..n]);
                write(&tmp[..n])?;
            }
            st.underruns.store(feed.underruns, Relaxed);
            st.queued.store(feed.target as u32 + keep as u32 / 2, Relaxed);
        }
        let _ = o.client.Stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two clocks 0.05 % apart: the level has to stay the same at every pitch
    /// and nothing may be added to the tone.
    #[test]
    fn sound_from_another_clock_stays_clear() {
        for hz in [200.0, 3000.0, 9000.0, 15000.0, 18000.0] {
            for steady in [false, true] {
                let (mut p, c) = rtrb::RingBuffer::new(16384);
                let mut f = if steady { Feed::steady(c) } else { Feed::new(c, 960) };
                let (mut n, mut due) = (0u64, 0.0);
                let mut out = Vec::new();
                for _ in 0..1200 {
                    due += 480.24;
                    while (n as f64) < due {
                        let v = 0.5 * (n as f64 * hz / 48000.0 * std::f64::consts::TAU).sin() as f32;
                        let _ = p.push([v, -v]);
                        n += 1;
                    }
                    let mut b = [[0.0; 2]; 480];
                    f.fill(&mut b);
                    out.extend_from_slice(&b);
                }
                // The loudest and the quietest moment after things have settled
                let l: Vec<f32> = out[240_000..].chunks(480).map(|c| (c.iter().map(|f| f[0] * f[0]).sum::<f32>() / 240.0).sqrt()).collect();
                let (lo, hi) = l.iter().fold((9f32, 0f32), |(a, b), &v| (a.min(v), b.max(v)));
                assert!(lo > 0.48 && hi < 0.52, "{hz} Hz, steady {steady}: {lo}..{hi}");
                assert_eq!(f.underruns, 0);
            }
        }
    }
}
