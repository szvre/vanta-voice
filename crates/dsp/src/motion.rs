//! Effects that move or break up: wobble, wah, flanger, water, bad signal,
//! stutter and old game sound.
use crate::filter::Noise;
use crate::fx::Delay;
use crate::SR;
use std::f32::consts::{PI, TAU};

/// Filter whose frequency may move all the time without clicking.
#[derive(Default)]
struct Sweep {
    g: f32,
    k: f32,
    a: f32,
    b: f32,
}
impl Sweep {
    fn tune(&mut self, hz: f32, q: f32) {
        self.g = (PI * hz.clamp(20.0, 20_000.0) / SR).tan();
        self.k = 1.0 / q;
    }
    /// Low-pass and band-pass
    #[inline]
    fn tick(&mut self, x: f32) -> (f32, f32) {
        let h = 1.0 / (1.0 + self.g * (self.g + self.k));
        let bp = (self.a + self.g * (x - self.b)) * h;
        let lp = self.b + self.g * bp;
        self.a = 2.0 * bp - self.a;
        self.b = 2.0 * lp - self.b;
        (lp, bp * self.k)
    }
}

/// Volume that goes up and down.
#[derive(Default)]
pub struct Wobble(f32);
impl Wobble {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32, hz: f32) -> f32 {
        self.0 = (self.0 + hz / SR).fract();
        x * (1.0 - amount * (0.5 - 0.5 * (self.0 * TAU).cos()))
    }
}

/// A mouth that opens and closes.
#[derive(Default)]
pub struct Wah {
    f: Sweep,
    ph: f32,
}
impl Wah {
    pub fn process(&mut self, w: &mut [f32], amount: f32, hz: f32) {
        self.ph = (self.ph + hz * w.len() as f32 / SR).fract();
        self.f.tune(350.0 * 7f32.powf(0.5 - 0.5 * (self.ph * TAU).cos()), 2.0);
        for s in w {
            *s = *s * (1.0 - amount) + self.f.tick(*s).1 * 1.9 * amount;
        }
    }
}

/// A copy a few milliseconds behind that slides back and forth.
pub struct Flanger {
    d: Delay,
    ph: f32,
}
impl Default for Flanger {
    fn default() -> Self {
        Self { d: Delay::new(512), ph: 0.0 }
    }
}
impl Flanger {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        self.ph = (self.ph + 0.35 / SR).fract();
        let y = self.d.read_frac(150.0 - 120.0 * (self.ph * TAU).cos());
        self.d.write(x + y * 0.6 * amount);
        (x + y * amount) * (1.0 - 0.3 * amount)
    }
}

/// Muffled, with a slow unsteady sway.
pub struct Water {
    f: [Sweep; 2],
    d: Delay,
    ph: f32,
}
impl Default for Water {
    fn default() -> Self {
        Self { f: Default::default(), d: Delay::new(1024), ph: 0.0 }
    }
}
impl Water {
    pub fn process(&mut self, w: &mut [f32], amount: f32) {
        self.ph = (self.ph + w.len() as f32 * 0.31 / SR).fract();
        let sway = 0.6 * (self.ph * TAU).sin() + 0.4 * (self.ph * 3.0 * TAU).sin();
        let hz = 16_000.0 * (420.0f32 / 16_000.0).powf(amount.sqrt()) * (1.0 + 0.35 * amount * sway);
        self.f[0].tune(hz, 0.8);
        self.f[1].tune(hz * 1.2, 0.7);
        for (i, s) in w.iter_mut().enumerate() {
            self.d.write(*s);
            let ph = self.ph + i as f32 * 0.31 / SR;
            let y = self.d.read_frac(1.0 + 180.0 * amount * (1.0 + (ph * 9.0 * TAU).sin()));
            let y = self.f[0].tick(y).0;
            *s = self.f[1].tick(y).0;
        }
    }
}

/// Fewer steps and fewer samples, like an old console.
#[derive(Default)]
pub struct Crush {
    ph: f32,
    held: f32,
}
impl Crush {
    #[inline]
    pub fn tick(&mut self, x: f32, steps: f32, rate: f32) -> f32 {
        self.ph += 14f32.powf(-rate);
        if self.ph >= 1.0 {
            self.ph -= 1.0;
            self.held = x;
        }
        if steps < 0.001 {
            return self.held;
        }
        // Steps get finer towards silence, so a quiet voice keeps its words.
        let n = 128.0 * (3.0f32 / 128.0).powf(steps);
        let v = (self.held.abs() * 60.0).ln_1p() / 61f32.ln();
        let q = (v * n).round() / n;
        let y = ((q * 61f32.ln()).exp_m1() / 60.0).copysign(self.held);
        self.held + (y - self.held) * (steps * 6.0).min(1.0)
    }
}

/// A call that keeps cutting out.
pub struct Dropout {
    r: Noise,
    left: u32,
    to: f32,
    g: f32,
}
impl Default for Dropout {
    fn default() -> Self {
        Self { r: Noise::new(515), left: 0, to: 1.0, g: 1.0 }
    }
}
impl Dropout {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        if self.left == 0 {
            self.left = 1400 + (self.r.tick().abs() * 5200.0) as u32;
            self.to = if self.r.tick().abs() < amount * 0.6 { 0.0 } else { 1.0 };
        }
        self.left -= 1;
        self.g += (self.to - self.g) * 0.012;
        x * self.g
    }
}

/// Says a piece again up to three times.
pub struct Stutter {
    d: Delay,
    r: Noise,
    /// How far back is played now and was played before
    now: usize,
    was: usize,
    mix: f32,
    left: usize,
    seen: usize,
}
impl Default for Stutter {
    fn default() -> Self {
        Self { d: Delay::new(32768), r: Noise::new(808), now: 0, was: 0, mix: 1.0, left: 0, seen: 0 }
    }
}
impl Stutter {
    /// Still something to finish after it was switched off
    pub fn busy(&self) -> bool {
        self.now > 0 || self.mix < 1.0
    }
    pub fn rest(&mut self) {
        self.seen = 0;
        self.left = 0;
    }
    fn go(&mut self, d: usize) {
        if d != self.now {
            self.was = self.now;
            self.now = d;
            self.mix = 0.0;
        }
    }
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32, ms: f32) -> f32 {
        self.d.write(x);
        self.seen += 1;
        if amount < 0.001 {
            if self.mix >= 1.0 {
                self.go(0);
            }
        } else if self.left == 0 {
            let n = (ms * 48.0) as usize;
            self.left = n;
            let again = self.r.tick().abs() < amount * 0.75;
            let d = self.now + n;
            self.go(if again && d <= n * 3 && d < 32_000 && d < self.seen { d } else { 0 });
        } else {
            self.left -= 1;
        }
        self.mix = (self.mix + 1.0 / 144.0).min(1.0);
        self.d.read(self.now) * self.mix + self.d.read(self.was) * (1.0 - self.mix)
    }
}
