use crate::filter::{Biquad, Noise};
use crate::{tc, SR};
use std::f32::consts::TAU;

fn ln_cosh(x: f32) -> f32 {
    let a = x.abs();
    a + (1.0 + (-2.0 * a).exp()).ln() - std::f32::consts::LN_2
}

/// tanh drive with first-order antiderivative anti-aliasing.
#[derive(Default)]
pub struct Drive {
    x1: f32,
    f1: f32,
}
impl Drive {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        let k = 1.0 + 24.0 * amount * amount;
        let v = x * k + 0.12 * amount;
        let f = ln_cosh(v);
        let d = v - self.x1;
        let y = if d.abs() > 1e-3 { (f - self.f1) / d } else { (0.5 * (v + self.x1)).tanh() };
        self.x1 = v;
        self.f1 = f;
        let m = (amount * 4.0).min(1.0);
        x * (1.0 - m) + y / k.powf(0.62) * m
    }
}

pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
}
impl Delay {
    pub fn new(n: usize) -> Self {
        Self { buf: vec![0.0; n.next_power_of_two()], pos: 0 }
    }
    #[inline]
    pub fn write(&mut self, x: f32) {
        self.pos = (self.pos + 1) & (self.buf.len() - 1);
        self.buf[self.pos] = x;
    }
    #[inline]
    pub fn read(&self, d: usize) -> f32 {
        self.buf[(self.pos + self.buf.len() - d) & (self.buf.len() - 1)]
    }
    #[inline]
    pub fn read_frac(&self, d: f32) -> f32 {
        let i = d as usize;
        let f = d - i as f32;
        self.read(i) * (1.0 - f) + self.read(i + 1) * f
    }
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// Three slowly moving copies.
pub struct Chorus {
    d: Delay,
    ph: f32,
}
impl Default for Chorus {
    fn default() -> Self {
        Self { d: Delay::new(2048), ph: 0.0 }
    }
}
impl Chorus {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        self.d.write(x);
        self.ph = (self.ph + 0.7 / SR).fract();
        let mut w = 0.0;
        for i in 0..3 {
            let p = (self.ph + i as f32 / 3.0).fract() * TAU;
            w += self.d.read_frac(480.0 + i as f32 * 170.0 + 90.0 * p.sin());
        }
        x * (1.0 - 0.35 * amount) + w * 0.42 * amount
    }
}

pub struct Echo {
    d: Delay,
    lp: f32,
}
impl Default for Echo {
    fn default() -> Self {
        Self { d: Delay::new(32768), lp: 0.0 }
    }
}
impl Echo {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32, ms: f32, repeats: f32) -> f32 {
        let r = self.d.read((ms * 48.0) as usize);
        self.lp += (r - self.lp) * 0.35;
        self.d.write(x + self.lp * (repeats * 1.1).min(0.94) * amount);
        x + self.lp * amount * 0.7
    }
    pub fn clear(&mut self) {
        self.d.clear();
        self.lp = 0.0;
    }
}

/// Eight-line feedback delay network with a Hadamard mix.
pub struct Reverb {
    l: [Delay; 8],
    lp: [f32; 8],
    pre: Delay,
}
const LENS: [f32; 8] = [1123.0, 1367.0, 1571.0, 1847.0, 2131.0, 2399.0, 2707.0, 3079.0];
impl Default for Reverb {
    fn default() -> Self {
        Self { l: std::array::from_fn(|_| Delay::new(8192)), lp: [0.0; 8], pre: Delay::new(2048) }
    }
}
impl Reverb {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32, size: f32) -> f32 {
        let scale = 0.35 + 1.1 * size;
        let fb = 0.66 + 0.29 * size;
        let damp = 0.55 - 0.25 * size;
        self.pre.write(x);
        let inp = self.pre.read(1 + (size * 1400.0) as usize);
        let mut v = [0f32; 8];
        for i in 0..8 {
            let r = self.l[i].read((LENS[i] * scale) as usize);
            self.lp[i] += (r - self.lp[i]) * damp;
            v[i] = self.lp[i];
        }
        let wet = v[0] - v[1] + v[2] - v[3] + v[4] - v[5] + v[6] - v[7];
        let mut h = 1;
        while h < 8 {
            let mut i = 0;
            while i < 8 {
                for j in i..i + h {
                    let (a, b) = (v[j], v[j + h]);
                    v[j] = a + b;
                    v[j + h] = a - b;
                }
                i += h * 2;
            }
            h *= 2;
        }
        for i in 0..8 {
            self.l[i].write(inp * 0.5 + v[i] * 0.353_553_4 * fb);
        }
        x * (1.0 - amount * 0.35) + wet * amount * 0.42
    }
    pub fn clear(&mut self) {
        self.l.iter_mut().for_each(|d| d.clear());
        self.lp = [0.0; 8];
        self.pre.clear();
    }
}

/// Small loudspeaker, channel noise and squelch.
pub struct Radio {
    f: [Biquad; 4],
    set: f32,
    noise: Noise,
    nf: Biquad,
    env: f32,
    open: bool,
    tail: u32,
    quiet: u32,
    crackle: f32,
}
impl Default for Radio {
    fn default() -> Self {
        let mut nf = Biquad::identity();
        nf.bandpass(1700.0, 0.6);
        Self { f: [Biquad::identity(); 4], set: -1.0, noise: Noise::new(4242), nf, env: 0.0, open: false, tail: 0, quiet: 0, crackle: 0.0 }
    }
}
impl Radio {
    pub fn update(&mut self, amount: f32) {
        if (amount - self.set).abs() > 0.002 {
            self.set = amount;
            let lo = 60.0 * (480.0f32 / 60.0).powf(amount);
            let hi = 15000.0 * (2700.0f32 / 15000.0).powf(amount);
            self.f[0].highpass(lo, 0.541);
            self.f[1].highpass(lo, 1.307);
            self.f[2].lowpass(hi, 0.541);
            self.f[3].lowpass(hi, 1.1);
        }
    }
    #[inline]
    pub fn tick(&mut self, x: f32, noise: f32, squelch: bool) -> f32 {
        let a = x.abs();
        self.env += (a - self.env) * if a > self.env { 0.02 } else { 0.0004 };
        if self.env > 0.012 {
            self.open = true;
            self.quiet = 0;
        } else if self.open {
            self.quiet += 1;
            if self.quiet > 4800 {
                self.open = false;
                if squelch {
                    self.tail = 6200;
                }
            }
        }
        let raw = self.noise.tick();
        let n = self.nf.tick(raw);
        if noise > 0.0 && raw.abs() > 0.99985 {
            self.crackle = raw.signum() * 0.5;
        }
        self.crackle *= 0.93;
        // Channel hiss is only there while somebody transmits.
        let mut level = noise * if self.open { 0.05 + self.env * 0.10 } else { 0.0 };
        if self.tail > 0 {
            self.tail -= 1;
            level += 0.16 * (self.tail as f32 / 6200.0).sqrt() * if self.tail > 5900 { 0.2 } else { 1.0 };
        }
        let mut y = x;
        for f in &mut self.f {
            y = f.tick(y);
        }
        y + n * level + self.crackle * noise * if self.open { 0.12 } else { 0.0 }
    }
}

/// Breath noise that follows the voice and pulses with the glottis.
pub struct Breath {
    noise: Noise,
    hp: Biquad,
    lp: Biquad,
    env: f32,
    k: f32,
}
impl Default for Breath {
    fn default() -> Self {
        let (mut hp, mut lp) = (Biquad::identity(), Biquad::identity());
        hp.highpass(2100.0, 0.6);
        lp.lowpass(9500.0, 0.6);
        Self { noise: Noise::new(991), hp, lp, env: 0.0, k: tc(0.0025) }
    }
}
impl Breath {
    #[inline]
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        self.env += (x.abs() - self.env) * self.k;
        let n = self.hp.tick(self.noise.tick());
        x * (1.0 - 0.12 * amount) + self.lp.tick(n) * self.env * amount * 0.55
    }
}
