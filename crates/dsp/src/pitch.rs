use crate::filter::Biquad;
use crate::history::History;
use crate::SR;

pub const DEC: usize = 4;
const SR_D: f32 = SR / DEC as f32;
const HOP: usize = 60; // 5 ms
const WIN: usize = 300; // 25 ms
const LAG_MIN: usize = 20; // 600 Hz
const LAG_MAX: usize = 200; // 60 Hz

/// Normalised autocorrelation tracker (McLeod style) on a 12 kHz copy of the voice.
pub struct PitchTracker {
    lp: [Biquad; 2],
    pub low: History,
    phase: usize,
    hop: usize,
    nsdf: [f32; LAG_MAX + 2],
    pub f0: f32,
    pub voiced: bool,
    pub clarity: f32,
    pub level: f32,
    last_lag: f32,
}

impl Default for PitchTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PitchTracker {
    pub fn new() -> Self {
        let mut lp = [Biquad::identity(); 2];
        lp[0].lowpass(1100.0, 0.541);
        lp[1].lowpass(1100.0, 1.307);
        Self {
            lp,
            low: History::new(4096),
            phase: 0,
            hop: 0,
            nsdf: [0.0; LAG_MAX + 2],
            f0: 0.0,
            voiced: false,
            clarity: 0.0,
            level: 0.0,
            last_lag: 0.0,
        }
    }

    /// Push one 48 kHz sample.
    #[inline]
    pub fn push(&mut self, x: f32) {
        let y = self.lp[0].tick(x);
        let y = self.lp[1].tick(y);
        self.phase += 1;
        if self.phase == DEC {
            self.phase = 0;
            self.low.push(y);
            self.hop += 1;
            if self.hop == HOP {
                self.hop = 0;
                self.analyse();
            }
        }
    }

    fn analyse(&mut self) {
        let span = WIN + LAG_MAX + 1;
        let x = self.low.slice(self.low.head - span as u64, span);
        // Newest samples sit at the end: compare the last WIN samples with older ones.
        let base = &x[LAG_MAX + 1..];
        let e0: f32 = base.iter().map(|v| v * v).sum();
        self.level = (e0 / WIN as f32).sqrt();
        if self.level < 0.0008 {
            self.voiced = false;
            self.clarity = 0.0;
            return;
        }
        let first = LAG_MIN - 1;
        let mut el: f32 = x[LAG_MAX + 1 - first..LAG_MAX + 1 - first + WIN].iter().map(|v| v * v).sum();
        for lag in first..=LAG_MAX + 1 {
            let o = LAG_MAX + 1 - lag;
            let seg = &x[o..o + WIN];
            let r: f32 = base.iter().zip(seg).map(|(a, b)| a * b).sum();
            self.nsdf[lag] = 2.0 * r / (e0 + el + 1e-9);
            if o > 0 {
                el += x[o - 1] * x[o - 1] - x[o + WIN - 1] * x[o + WIN - 1];
            }
        }
        let prev = if self.voiced { self.last_lag } else { 0.0 };
        let is_peak = |n: &[f32], l: usize| n[l] > n[l - 1] && n[l] >= n[l + 1];
        let score = |n: &[f32], l: usize| {
            let near = prev > 0.0 && (l as f32 / prev - 1.0).abs() < 0.18;
            n[l] + if near { 0.10 } else { 0.0 }
        };
        let mut best = 0.0f32;
        for l in LAG_MIN..=LAG_MAX {
            if is_peak(&self.nsdf, l) {
                best = best.max(score(&self.nsdf, l));
            }
        }
        let mut pick = 0;
        for l in LAG_MIN..=LAG_MAX {
            if is_peak(&self.nsdf, l) && score(&self.nsdf, l) >= best * 0.88 {
                pick = l;
                break;
            }
        }
        let need = if self.voiced { 0.42 } else { 0.60 };
        self.clarity = if pick > 0 { self.nsdf[pick] } else { 0.0 };
        if pick == 0 || self.clarity < need {
            self.voiced = false;
            return;
        }
        let (a, b, c) = (self.nsdf[pick - 1], self.nsdf[pick], self.nsdf[pick + 1]);
        let den = a - 2.0 * b + c;
        let frac = if den.abs() > 1e-9 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
        self.last_lag = pick as f32 + frac;
        self.f0 = SR_D / self.last_lag;
        self.voiced = true;
    }
}
