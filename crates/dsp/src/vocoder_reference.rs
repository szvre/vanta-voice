//! The first, plain vocoder. Only used by a test that compares the two.
use crate::filter::{Biquad, Noise};
use crate::{tc, SR};

const BANDS: usize = 22;

/// Channel vocoder: the voice shapes a bright synthetic buzz.
pub struct Vocoder {
    an: [[Biquad; 2]; BANDS],
    sy: [[Biquad; 2]; BANDS],
    env: [f32; BANDS],
    phase: f32,
    phase2: f32,
    noise: Noise,
    att: f32,
    rel: f32,
    voiced: f32,
}

impl Default for Vocoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Vocoder {
    pub fn new() -> Self {
        let mut an = [[Biquad::identity(); 2]; BANDS];
        let (lo, hi) = (110f32, 9500f32);
        let r = (hi / lo).powf(1.0 / (BANDS as f32 - 1.0));
        let q = 1.0 / (r.sqrt() - 1.0 / r.sqrt()) * 0.8;
        for (i, b) in an.iter_mut().enumerate() {
            let f = lo * r.powi(i as i32);
            b[0].bandpass(f, q);
            b[1].bandpass(f, q);
        }
        Self { sy: an, an, env: [0.0; BANDS], phase: 0.0, phase2: 0.5, noise: Noise::new(77), att: tc(0.002), rel: tc(0.018), voiced: 1.0 }
    }

    fn saw(phase: &mut f32, dt: f32) -> f32 {
        *phase += dt;
        if *phase >= 1.0 {
            *phase -= 1.0;
        }
        let t = *phase;
        let blep = if t < dt {
            let x = t / dt;
            x + x - x * x - 1.0
        } else if t > 1.0 - dt {
            let x = (t - 1.0) / dt;
            x * x + x + x + 1.0
        } else {
            0.0
        };
        2.0 * t - 1.0 - blep
    }

    #[inline]
    pub fn tick(&mut self, x: f32, hz: f32, voiced: bool) -> f32 {
        self.voiced += (if voiced { 1.0 } else { 0.0 } - self.voiced) * 0.002;
        let hz = hz.clamp(40.0, 500.0);
        let c = Self::saw(&mut self.phase, hz / SR) + 0.6 * Self::saw(&mut self.phase2, hz * 1.006 / SR);
        let n = self.noise.tick();
        let mut y = 0.0;
        for i in 0..BANDS {
            let a = self.an[i][0].tick(x);
            let a = self.an[i][1].tick(a).abs();
            let e = &mut self.env[i];
            *e += (a - *e) * if a > *e { self.att } else { self.rel };
            // Consonants are noise in the upper bands, whatever the pitch does.
            let hiss = (1.0 - self.voiced * 0.9) * (i as f32 / BANDS as f32).min(0.8) + if i > 16 { 0.35 } else { 0.0 };
            // Tilt the carrier up: a saw loses 6 dB per octave.
            let tilt = 0.35 + 0.16 * i as f32;
            let s = self.sy[i][0].tick((c * (1.0 - hiss) * tilt + n * hiss * 1.6) * *e);
            y += self.sy[i][1].tick(s);
        }
        y * 7.0
    }
}
