//! Pitch-synchronous overlap-add with independent formant control.
//!
//! Every glottal cycle is cut out as one grain. Re-spacing the grains changes
//! the pitch and leaves the vocal tract alone; resampling inside a grain moves
//! the formants and leaves the pitch alone.
use crate::filter::{Biquad, Noise};
use crate::history::History;
use crate::pitch::{PitchTracker, DEC};
use crate::SR;

const MARKS: usize = 128;
const UNVOICED_P: f32 = 192.0; // 4 ms
const PHASES: usize = 256;
const TAPS: usize = 8;
/// Widest output grain allowed relative to the input grain (lowest formant shift).
const MAX_STRETCH: f32 = 1.45;

#[derive(Clone, Copy, Default)]
struct Mark {
    t: f64,
    p: f32,
    voiced: bool,
}

/// Shared analysis: one per microphone, however many voices are layered on top.
pub struct Analyzer {
    pub hist: History,
    /// Only the part above 3 kHz, where a voice is mostly air
    air: History,
    edge: [Biquad; 2],
    pub tracker: PitchTracker,
    marks: [Mark; MARKS],
    count: u64,
    max_p: f32,
    pub delay: u64,
    pub mean_log_f0: f32,
    pub f0_seen: f32,
    learned: f32,
    /// Cycles continued without a clear pitch, and their length
    coast: u32,
    steady: f32,
}

impl Analyzer {
    /// `min_f0` sets the latency: lower voices need longer grains.
    pub fn new(min_f0: f32) -> Self {
        let max_p = SR / min_f0;
        let hist = History::new(16384);
        let start = hist.head as f64;
        let mut edge = [Biquad::identity(); 2];
        edge[0].highpass(3400.0, 0.541);
        edge[1].highpass(3400.0, 1.307);
        let mut marks = [Mark::default(); MARKS];
        marks[0] = Mark { t: start, p: UNVOICED_P, voiced: false };
        Self {
            hist,
            air: History::new(16384),
            edge,
            tracker: PitchTracker::new(),
            marks,
            count: 1,
            max_p,
            delay: (max_p + max_p * MAX_STRETCH) as u64 + 16,
            mean_log_f0: 0.0,
            f0_seen: 0.0,
            learned: 0.0,
            coast: 0,
            steady: UNVOICED_P,
        }
    }

    fn last(&self) -> Mark {
        self.marks[((self.count - 1) as usize) % MARKS]
    }

    fn add(&mut self, m: Mark) {
        self.marks[(self.count as usize) % MARKS] = m;
        self.count += 1;
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.hist.push(x);
        let a = self.edge[0].tick(x);
        self.air.push(self.edge[1].tick(a));
        self.tracker.push(x);
        self.advance();
    }

    fn advance(&mut self) {
        loop {
            let last = self.last();
            let mut voiced = self.tracker.voiced && self.tracker.f0 > 0.0;
            let mut p = if voiced { (SR / self.tracker.f0).min(self.max_p) } else { UNVOICED_P };
            if voiced {
                self.coast = 0;
                self.steady = p;
            } else if last.voiced && self.tracker.clarity > 0.22 && self.tracker.level > 0.004 && (self.coast as f32) * self.steady < SR * 0.06 {
                // Creaky ends of words are still voice. Dropping them would let the original pitch through.
                // The length stays fixed: following it here could shrink it to nothing.
                self.coast += 1;
                voiced = true;
                p = self.steady;
            }
            let look = if voiced { p * 0.85 } else { p * 0.5 };
            if (self.hist.head as f64) < last.t + p as f64 + look as f64 + 8.0 {
                return;
            }
            if !voiced {
                self.add(Mark { t: last.t + p as f64, p, voiced: false });
                continue;
            }
            if self.coast == 0 {
                let l = self.tracker.f0.log2();
                if self.mean_log_f0 == 0.0 {
                    // A likely voice to begin with, so that one odd first reading does no harm.
                    self.mean_log_f0 = 0.5 * l + 0.5 * 128f32.log2();
                }
                // Learn by time, not by cycle: high notes have more cycles and would count too much.
                self.learned += p / SR;
                self.mean_log_f0 += (l - self.mean_log_f0) * (p / SR / self.learned.clamp(0.25, 3.0)).min(1.0);
                self.f0_seen = self.tracker.f0;
            }
            let t = if last.voiced { self.follow(last, p) } else { self.onset(last, p) };
            let gap = ((t - last.t) as f32).clamp(p * 0.7, p * 1.3);
            let p = if last.voiced { gap.min(self.max_p) } else { p };
            self.add(Mark { t, p, voiced: true });
        }
    }

    /// First cycle of a voiced stretch: start on the strongest point.
    fn onset(&self, last: Mark, p: f32) -> f64 {
        let from = (last.t + p as f64 * 0.5) as u64;
        let len = p as usize;
        let from = from.min(self.hist.head - len as u64 - 1);
        self.energy_peak(from, len, p)
    }

    fn energy_peak(&self, from: u64, len: usize, p: f32) -> f64 {
        let half = (p * 0.10) as u64 + 1;
        let from = from.min(self.hist.head - len as u64 - half);
        let x = self.hist.slice(from - half, len + 2 * half as usize);
        let w = 2 * half as usize;
        let mut e: f32 = x[..w].iter().map(|v| v * v).sum();
        let (mut best, mut at) = (e, 0);
        for i in 0..len {
            if e > best {
                best = e;
                at = i;
            }
            if i + w < x.len() {
                e += x[i + w] * x[i + w] - x[i] * x[i];
            }
        }
        from as f64 + at as f64
    }

    /// Next cycle: the place that looks most like the previous cycle. Coarse
    /// search on the 12 kHz copy, then refined below one sample at 48 kHz.
    fn follow(&self, last: Mark, p: f32) -> f64 {
        let low = &self.tracker.low;
        // Both ring heads count from their own buffer size, so convert by distance from now.
        let to_low = |t: f64| low.head as i64 - ((self.hist.head as f64 - t) / DEC as f64) as i64;
        let seg = (p / DEC as f32 * 0.9) as usize;
        let reach = ((p * 0.16) / DEC as f32).max(2.0) as i64;
        let a0 = to_low(last.t) - seg as i64 / 2;
        let b0 = to_low(last.t + p as f64) - seg as i64 / 2;
        let newest = low.head as i64 - seg as i64;
        let a = low.slice(a0 as u64, seg);
        let (mut best, mut off) = (f32::MIN, 0i64);
        for d in -reach..=reach {
            let s = b0 + d;
            if s > newest {
                break;
            }
            let b = low.slice(s as u64, seg);
            let c = corr(a, b) - 0.02 * (d as f32 / reach as f32).abs();
            if c > best {
                best = c;
                off = d;
            }
        }
        let guess = last.t + p as f64 + off as f64 * DEC as f64;
        let n = (p * 0.8) as usize;
        let a0 = last.t.round() as i64 - n as i64 / 2;
        let g0 = guess.round() as i64 - n as i64 / 2;
        let newest = self.hist.head as i64 - n as i64;
        let a = self.hist.slice(a0 as u64, n);
        let mut c = [0f32; 13];
        let (mut bi, mut bv) = (6usize, f32::MIN);
        for (i, v) in c.iter_mut().enumerate() {
            let s = (g0 + i as i64 - 6).min(newest);
            *v = corr(a, self.hist.slice(s as u64, n));
            if *v > bv {
                bv = *v;
                bi = i;
            }
        }
        let mut frac = 0.0;
        if bi > 0 && bi < 12 {
            let den = c[bi - 1] - 2.0 * c[bi] + c[bi + 1];
            if den.abs() > 1e-9 {
                frac = (0.5 * (c[bi - 1] - c[bi + 1]) / den).clamp(-0.5, 0.5);
            }
        }
        let rounding = last.t - last.t.round();
        let mut t = guess.round() + (bi as f64 - 6.0) + frac as f64 + rounding;
        // Drift slowly towards the energy peak so the grain edges stay in the quiet part.
        let from = (t - p as f64 * 0.5) as u64;
        let peak = self.energy_peak(from, p as usize, p);
        t += ((peak - t) * 0.04).clamp(-(p as f64) * 0.004, p as f64 * 0.004);
        t.max(last.t + p as f64 * 0.7)
    }

    /// The cycle nearest to `t`, the one on its other side, and how much of that one to mix in.
    fn around(&self, t: f64) -> (Mark, Option<(Mark, f32)>) {
        let (k, m) = self.nearest(t);
        let j = if t > m.t { k + 1 } else { k.wrapping_sub(1) };
        if !m.voiced || j >= self.count || j + (MARKS as u64) <= self.count {
            return (m, None);
        }
        let o = self.marks[(j as usize) % MARKS];
        let gap = (o.t - m.t).abs() as f32;
        if !o.voiced || (o.p / m.p - 1.0).abs() > 0.12 || gap > m.p * 1.3 {
            return (m, None);
        }
        // Pure cycles near their own centre, a soft change halfway between them.
        let a = ((t - m.t).abs() as f32 / gap - 0.5) * 2.0 + 0.5;
        (m, (a > 0.02).then_some((o, a)))
    }

    fn nearest(&self, t: f64) -> (u64, Mark) {
        let mut best = self.last();
        let mut k = self.count - 1;
        let mut at = k;
        let oldest = self.count.saturating_sub(MARKS as u64 - 1);
        while k > oldest {
            k -= 1;
            let m = self.marks[(k as usize) % MARKS];
            if (m.t - t).abs() <= (best.t - t).abs() {
                best = m;
                at = k;
            } else {
                break;
            }
        }
        (at, best)
    }

    pub fn is_voiced(&self) -> bool {
        self.last().voiced
    }
}

fn corr(a: &[f32], b: &[f32]) -> f32 {
    let (mut r, mut ea, mut eb) = (0.0f32, 1e-9f32, 1e-9f32);
    for (x, y) in a.iter().zip(b) {
        r += x * y;
        ea += x * x;
        eb += y * y;
    }
    r / (ea * eb).sqrt()
}

/// What one voice layer should do right now.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub ratio: f32,
    /// 1 = the speaker's own melody, 0 = monotone, above 1 = livelier
    pub intonation: f32,
    /// Octaves the melody may fall below its average, 0 for no limit
    pub floor: f32,
    /// More than 0 replaces the melody completely with this pitch
    pub fixed_hz: f32,
    /// 0..1 pull to the nearest semitone
    pub quantise: f32,
    pub formant: f32,
    pub jitter: f32,
    pub tremor: f32,
    pub tremor_hz: f32,
    /// 0..1 fresh air in every cycle. Raising the pitch uses each cycle twice, and
    /// hearing the same air twice is what makes a changed voice buzz like a robot.
    pub air: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self { ratio: 1.0, intonation: 1.0, floor: 0.0, fixed_hz: 0.0, quantise: 0.0, formant: 1.0, jitter: 0.0, tremor: 0.0, tremor_hz: 5.0, air: 0.0 }
    }
}

pub struct Synth {
    ola: Vec<f32>,
    mask: usize,
    read: u64,
    next: f64,
    sinc: Vec<[f32; TAPS]>,
    noise: Noise,
    trem: f32,
    line: f32,
    held: f32,
    pub out_f0: f32,
    pub pulse: f32,
}

impl Synth {
    pub fn new(an: &Analyzer, seed: u32) -> Self {
        let mut sinc = Vec::with_capacity(PHASES + 1);
        for ph in 0..=PHASES {
            let f = ph as f32 / PHASES as f32;
            let mut k = [0f32; TAPS];
            let mut sum = 0.0;
            for (i, v) in k.iter_mut().enumerate() {
                let x = i as f32 - 3.0 - f;
                let s = if x.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * x).sin() / (std::f32::consts::PI * x) };
                let w = 0.5 + 0.5 * (std::f32::consts::PI * x / 4.05).cos();
                *v = s * w.max(0.0);
                sum += *v;
            }
            k.iter_mut().for_each(|v| *v /= sum);
            sinc.push(k);
        }
        let read = an.hist.head - an.delay;
        Self {
            ola: vec![0.0; 8192],
            mask: 8191,
            read,
            next: read as f64,
            sinc,
            noise: Noise::new(seed),
            trem: 0.0,
            line: 0.0,
            held: 0.0,
            out_f0: 0.0,
            pulse: 0.0,
        }
    }

    /// Jump to now, for a layer that has been switched off for a while.
    pub fn resync(&mut self, an: &Analyzer) {
        self.ola.fill(0.0);
        self.read = an.hist.head - an.delay;
        self.next = self.read as f64;
    }

    /// Next output sample. Call once after each `Analyzer::push`.
    #[inline]
    pub fn tick(&mut self, an: &Analyzer, sh: &Shape) -> f32 {
        let horizon = (self.read + 1) as f64 + (an.max_p * MAX_STRETCH) as f64;
        while self.next < horizon {
            self.grain(an, sh);
        }
        let i = (self.read as usize) & self.mask;
        let y = self.ola[i];
        self.ola[i] = 0.0;
        self.read += 1;
        y
    }

    #[inline(never)]
    fn grain(&mut self, an: &Analyzer, sh: &Shape) {
        let (m, other) = an.around(self.next);
        let mut beta = sh.formant.clamp(1.0 / MAX_STRETCH, 2.2);
        if !m.voiced {
            // S, F and T come from the teeth and lips, which differ far less between people than the throat.
            beta = beta.powf(0.45);
        }
        let wi = m.p.min(an.max_p);
        let wo = wi / beta;
        let mut step = m.p;
        if m.voiced {
            let f = SR / m.p;
            let mut l = self.melody(f.log2(), m.p);
            let mean = if an.mean_log_f0 > 0.0 { an.mean_log_f0 } else { l };
            let mut d = (l - mean) * sh.intonation;
            if sh.floor > 0.0 && d < 0.0 {
                d = -sh.floor * (-d / sh.floor).tanh();
            }
            l = mean + d;
            let mut fo = 2f32.powf(l) * sh.ratio;
            if sh.fixed_hz > 0.0 {
                fo = sh.fixed_hz;
            }
            if sh.quantise > 0.0 {
                let n = 12.0 * (fo / 440.0).log2();
                fo = 440.0 * 2f32.powf((n + (n.round() - n) * sh.quantise) / 12.0);
            }
            if sh.tremor > 0.0 {
                self.trem = (self.trem + sh.tremor_hz * m.p / SR).fract();
                fo *= 1.0 + sh.tremor * 0.045 * (self.trem * std::f32::consts::TAU).sin();
            }
            if sh.air > 0.0 {
                // No throat repeats itself exactly.
                fo *= 1.0 + sh.air * 0.006 * self.noise.tick();
            }
            if sh.jitter > 0.0 {
                fo *= 1.0 + sh.jitter * 0.05 * self.noise.tick();
            }
            fo = fo.clamp(35.0, 900.0);
            self.out_f0 = fo;
            step = SR / fo;
        } else {
            self.out_f0 = 0.0;
            self.line = 0.0;
            // An even grid would put a faint 250 Hz buzz on every S.
            step *= 1.0 + 0.35 * self.noise.tick();
        }
        // Keep the power level when grains crowd together or thin out.
        let gain = (step / wo).sqrt().min(1.25);
        match other {
            Some((o, a)) => {
                self.lay(an, m.t, beta, wo, gain * (1.0 - a));
                self.lay(an, o.t, beta, wo, gain * a);
            }
            None => self.lay(an, m.t, beta, wo, gain),
        }
        if m.voiced && sh.air > 0.0 {
            // Trade the air of this cycle for air from a little earlier, at the same power.
            let turn = sh.air * std::f32::consts::FRAC_PI_2;
            let back = m.p as f64 * (0.55 + 0.45 * self.noise.tick() as f64);
            self.lay_air(an, m.t, beta, wo, gain * (turn.cos() - 1.0));
            self.lay_air(an, m.t - back, beta, wo, gain * turn.sin());
        }
        self.next += step as f64;
    }

    /// The speaker's melody without single wrong readings, which would be heard as a yodel.
    fn melody(&mut self, l: f32, p: f32) -> f32 {
        if self.line == 0.0 {
            self.line = l;
            self.held = 0.0;
        } else if (l - self.line).abs() > 0.22 && self.held < SR * 0.022 {
            self.held += p;
        } else {
            self.held = 0.0;
            self.line += (l - self.line) * (p / (SR * 0.006)).min(1.0);
        }
        self.line
    }

    /// Add one windowed cycle, taken around `t`, at the place of the next output cycle.
    fn lay(&mut self, an: &Analyzer, t: f64, beta: f32, wo: f32, gain: f32) {
        self.put(&an.hist, t, beta, wo, gain);
    }
    fn lay_air(&mut self, an: &Analyzer, t: f64, beta: f32, wo: f32, gain: f32) {
        self.put(&an.air, t, beta, wo, gain);
    }

    fn put(&mut self, hist: &History, t: f64, beta: f32, wo: f32, gain: f32) {
        let first = (self.next - wo as f64).ceil().max(self.read as f64) as u64;
        let end = (self.next + wo as f64).floor() as u64;
        let len = (end.saturating_sub(first) + 1) as usize;
        let src0 = t + (first as f64 - self.next) * beta as f64;
        let base = src0.floor() as i64 - 4;
        let need = (len as f64 * beta as f64) as usize + TAPS + 6;
        let avail = (hist.head as i64 - base).max(0) as usize;
        let src = hist.slice(base as u64, need.min(avail));
        // Hann window by rotation, no cosine per sample.
        let dw = std::f32::consts::PI / wo;
        let mut ph = ((first as f64 - self.next) as f32) * dw;
        let mut pos = (src0 - base as f64) as f32;
        for k in 0..len {
            let i = pos as usize;
            if i + TAPS - 3 > src.len() {
                break;
            }
            let fr = &self.sinc[((pos - i as f32) * PHASES as f32) as usize];
            let s = &src[i - 3..i + TAPS - 3];
            let mut v = 0.0;
            for t in 0..TAPS {
                v += s[t] * fr[t];
            }
            let w = 0.5 + 0.5 * fast_cos(ph);
            self.ola[((first + k as u64) as usize) & self.mask] += v * w * gain;
            pos += beta;
            ph += dw;
        }
    }
}

/// Cosine for -PI..PI, error below 0.0001.
#[inline]
pub fn fast_cos(x: f32) -> f32 {
    let x = x.abs().min(std::f32::consts::PI);
    let y = std::f32::consts::FRAC_PI_2 - x;
    let y2 = y * y;
    y * (1.0 - y2 * (1.0 / 6.0 - y2 * (1.0 / 120.0 - y2 * (1.0 / 5040.0 - y2 / 362_880.0))))
}
