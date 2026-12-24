use crate::{db, tc};

/// Noise gate with separate open and close levels plus a hold time.
pub struct Gate {
    env: f32,
    /// The same without the low tones, where "h", "s" and "f" are
    soft: f32,
    low: f32,
    gain: f32,
    hold: u32,
    pub open: bool,
}
impl Default for Gate {
    fn default() -> Self {
        Self { env: 0.0, soft: 0.0, low: 0.0, gain: 0.0, hold: 0, open: false }
    }
}
impl Gate {
    pub fn process(&mut self, x: &mut [f32], threshold_db: f32) {
        let on = db(threshold_db);
        let off = on * 0.5;
        let (fall, up, down) = (tc(0.03), tc(0.002), tc(0.08));
        let edge = 1.0 - (-std::f32::consts::TAU * 700.0 / crate::SR).exp();
        for s in x {
            let a = s.abs();
            self.env = if a > self.env { a } else { self.env + (a - self.env) * fall };
            // A word can begin with a breath far quieter than its vowel: "hi" must not become "I".
            self.low += (*s - self.low) * edge;
            let h = (*s - self.low).abs();
            self.soft += (h - self.soft) * if h > self.soft { 0.02 } else { fall };
            if self.env > on || self.soft > on * 0.12 {
                self.open = true;
                self.hold = 7200;
            } else if self.env < off && self.soft < on * 0.06 {
                if self.hold > 0 {
                    self.hold -= 1;
                } else {
                    self.open = false;
                }
            }
            let t = if self.open { 1.0 } else { 0.0 };
            self.gain += (t - self.gain) * if self.open { up } else { down };
            *s *= self.gain;
        }
    }
}

/// One-knob voice compressor with a soft knee.
#[derive(Default)]
pub struct Compressor {
    env: f32,
}
impl Compressor {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32, att: f32, rel: f32) -> f32 {
        let a = x * x;
        self.env += (a - self.env) * if a > self.env { att } else { rel };
        let lvl = 10.0 * (self.env + 1e-10).log10();
        let thr = -18.0 - 16.0 * amount;
        let slope = 1.0 - 1.0 / (1.0 + 5.0 * amount);
        let over = lvl - thr;
        let red = if over <= -5.0 {
            0.0
        } else if over >= 5.0 {
            over * slope
        } else {
            slope * (over + 5.0) * (over + 5.0) / 20.0
        };
        x * db(-red + amount * 9.0)
    }
}

/// Look-ahead limiter: the last stage before every device, so nothing can clip.
pub struct Limiter {
    buf: [[f32; 2]; Self::LOOK],
    pos: usize,
    gain: f32,
    hold: usize,
    target: f32,
    pub reduction: f32,
}
impl Default for Limiter {
    fn default() -> Self {
        Self { buf: [[0.0; 2]; Self::LOOK], pos: 0, gain: 1.0, hold: 0, target: 1.0, reduction: 1.0 }
    }
}
impl Limiter {
    pub const LOOK: usize = 72; // 1.5 ms
    const CEIL: f32 = 0.944; // -0.5 dBFS

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.tick2([x, x])[0]
    }

    /// Both channels share one gain, so the stereo image stays put.
    #[inline]
    pub fn tick2(&mut self, x: [f32; 2]) -> [f32; 2] {
        let x = x.map(|v| if v.is_finite() { v } else { 0.0 });
        let need = (Self::CEIL / x[0].abs().max(x[1].abs()).max(1e-9)).min(1.0);
        if need <= self.target {
            self.target = need;
            self.hold = Self::LOOK * 2;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.target += (1.0 - self.target) * 0.0004;
            self.target = self.target.min(need);
        }
        self.gain += (self.target - self.gain) * if self.target < self.gain { 0.075 } else { 0.01 };
        let y = std::mem::replace(&mut self.buf[self.pos], x);
        self.pos = (self.pos + 1) % Self::LOOK;
        self.reduction = self.gain;
        y.map(|v| (v * self.gain).clamp(-0.98, 0.98))
    }
}

/// Keeps a processed voice as loud as the natural one, whatever the effect does.
#[derive(Default)]
pub struct LoudnessMatch {
    a: f32,
    b: f32,
    gain_db: f32,
}
impl LoudnessMatch {
    pub fn process(&mut self, dry_energy: f32, wet: &mut [f32]) {
        let n = wet.len().max(1) as f32;
        let we = wet.iter().map(|v| v * v).sum::<f32>() / n;
        let from = db(self.gain_db);
        if dry_energy > 2e-5 && we > 1e-9 {
            let k = 1.0 - (-n / (0.35 * crate::SR)).exp();
            if self.a == 0.0 {
                self.a = dry_energy;
                self.b = we;
            }
            self.a += (dry_energy - self.a) * k;
            self.b += (we - self.b) * k;
            let want = (10.0 * (self.a / self.b).log10()).clamp(-14.0, 14.0);
            self.gain_db += (want - self.gain_db) * k;
        }
        let to = db(self.gain_db);
        let d = (to - from) / n;
        let mut g = from;
        for s in wet {
            g += d;
            *s *= g;
        }
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;
    fn hiss(n: usize, a: f32, r: &mut u32) -> Vec<f32> {
        (0..n).map(|_| { *r = r.wrapping_mul(1664525).wrapping_add(1013904223); (*r as f32 / u32::MAX as f32 - 0.5) * 2.0 * a }).collect()
    }
    #[test]
    fn a_soft_h_passes_and_a_quiet_room_does_not() {
        let (mut g, mut r) = (Gate::default(), 1);
        // Room at -72 dB
        let mut room = hiss(48_000, 0.00025, &mut r);
        g.process(&mut room, -48.0);
        assert!(!g.open && room[24_000..].iter().all(|v| v.abs() < 1e-5));
        // 120 ms of breath at -56 dB, as in "hi" on a quiet microphone
        let h = hiss(5760, 0.0016, &mut r);
        let mut y = h.clone();
        g.process(&mut y, -48.0);
        let e = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(e(&y) > e(&h) * 0.8, "{}", e(&y) / e(&h));
        // And it closes again
        let mut room = hiss(48_000, 0.00025, &mut r);
        g.process(&mut room, -48.0);
        assert!(!g.open);
    }
}
