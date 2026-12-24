use crate::SR;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn identity() -> Self {
        Self { b0: 1.0, ..Default::default() }
    }

    fn set(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        let k = 1.0 / a0;
        self.b0 = b0 * k;
        self.b1 = b1 * k;
        self.b2 = b2 * k;
        self.a1 = a1 * k;
        self.a2 = a2 * k;
    }

    fn w(freq: f32, q: f32) -> (f32, f32) {
        let w = 2.0 * PI * freq.clamp(5.0, SR * 0.49) / SR;
        (w.cos(), w.sin() / (2.0 * q))
    }

    pub fn lowpass(&mut self, f: f32, q: f32) {
        let (c, a) = Self::w(f, q);
        self.set((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a);
    }

    pub fn highpass(&mut self, f: f32, q: f32) {
        let (c, a) = Self::w(f, q);
        self.set((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a);
    }

    pub fn bandpass(&mut self, f: f32, q: f32) {
        let (c, a) = Self::w(f, q);
        self.set(a, 0.0, -a, 1.0 + a, -2.0 * c, 1.0 - a);
    }

    pub fn peak(&mut self, f: f32, q: f32, gain_db: f32) {
        let (c, a) = Self::w(f, q);
        let g = 10f32.powf(gain_db / 40.0);
        self.set(1.0 + a * g, -2.0 * c, 1.0 - a * g, 1.0 + a / g, -2.0 * c, 1.0 - a / g);
    }

    pub fn low_shelf(&mut self, f: f32, gain_db: f32) {
        let (c, a) = Self::w(f, 0.707);
        let g = 10f32.powf(gain_db / 40.0);
        let s = 2.0 * g.sqrt() * a;
        self.set(
            g * ((g + 1.0) - (g - 1.0) * c + s),
            2.0 * g * ((g - 1.0) - (g + 1.0) * c),
            g * ((g + 1.0) - (g - 1.0) * c - s),
            (g + 1.0) + (g - 1.0) * c + s,
            -2.0 * ((g - 1.0) + (g + 1.0) * c),
            (g + 1.0) + (g - 1.0) * c - s,
        );
    }

    pub fn high_shelf(&mut self, f: f32, gain_db: f32) {
        let (c, a) = Self::w(f, 0.707);
        let g = 10f32.powf(gain_db / 40.0);
        let s = 2.0 * g.sqrt() * a;
        self.set(
            g * ((g + 1.0) + (g - 1.0) * c + s),
            -2.0 * g * ((g - 1.0) + (g + 1.0) * c),
            g * ((g + 1.0) + (g - 1.0) * c - s),
            (g + 1.0) - (g - 1.0) * c + s,
            2.0 * ((g - 1.0) - (g + 1.0) * c),
            (g + 1.0) - (g - 1.0) * c - s,
        );
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// xorshift noise in -1..1
#[derive(Clone)]
pub struct Noise(u32);
impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }
    #[inline]
    pub fn tick(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as i32) as f32 / 2_147_483_648.0
    }
}
