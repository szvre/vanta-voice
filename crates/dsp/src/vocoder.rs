use crate::filter::Noise;
use crate::{tc, SR};
use std::f32::consts::PI;

const BANDS: usize = 22;
/// Rounded up so the compiler can work on whole groups of bands at once
const LANES: usize = 24;
type Lanes = [f32; LANES];

/// One band-pass filter per lane, side by side in memory.
#[derive(Clone, Copy)]
struct Bank {
    b: Lanes,
    a1: Lanes,
    a2: Lanes,
    z1: Lanes,
    z2: Lanes,
}

impl Bank {
    fn new(freq: impl Fn(usize) -> f32, q: f32) -> Self {
        let z = [0.0; LANES];
        let mut s = Self { b: z, a1: z, a2: z, z1: z, z2: z };
        for i in 0..BANDS {
            let w = 2.0 * PI * freq(i) / SR;
            let a = w.sin() / (2.0 * q);
            let k = 1.0 / (1.0 + a);
            s.b[i] = a * k;
            s.a1[i] = -2.0 * w.cos() * k;
            s.a2[i] = (1.0 - a) * k;
        }
        s
    }

    #[inline]
    fn tick(&mut self, x: &mut Lanes) {
        for i in 0..LANES {
            let v = x[i] * self.b[i];
            let y = v + self.z1[i];
            self.z1[i] = -self.a1[i] * y + self.z2[i];
            self.z2[i] = -v - self.a2[i] * y;
            x[i] = y;
        }
    }
}

/// Channel vocoder: the voice shapes a bright synthetic buzz.
pub struct Vocoder {
    an: [Bank; 2],
    sy: [Bank; 2],
    env: Lanes,
    /// How much of the carrier's hiss each band takes while silent and voiced
    quiet: Lanes,
    top: Lanes,
    tilt: Lanes,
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
        let (lo, hi) = (110f32, 9500f32);
        let r = (hi / lo).powf(1.0 / (BANDS as f32 - 1.0));
        let q = 1.0 / (r.sqrt() - 1.0 / r.sqrt()) * 0.8;
        let an = [Bank::new(|i| lo * r.powi(i as i32), q); 2];
        let lane = |f: &dyn Fn(usize) -> f32| -> Lanes { std::array::from_fn(|i| if i < BANDS { f(i) } else { 0.0 }) };
        Self { sy: an, an, env: [0.0; LANES],
            // Consonants are noise in the upper bands, whatever the pitch does.
            quiet: lane(&|i| (i as f32 / BANDS as f32).min(0.8)),
            top: lane(&|i| if i > 16 { 0.35 } else { 0.0 }),
            // Tilt the carrier up: a saw loses 6 dB per octave.
            tilt: lane(&|i| 0.35 + 0.16 * i as f32),
             phase: 0.0, phase2: 0.5, noise: Noise::new(77), att: tc(0.002), rel: tc(0.018), voiced: 1.0 }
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

    /// The same words with only air: every band gets noise, the lowest ones little.
    #[inline]
    pub fn whisper(&mut self, x: f32) -> f32 {
        let n = self.noise.tick();
        let mut a = [x; LANES];
        self.an[0].tick(&mut a);
        self.an[1].tick(&mut a);
        let mut s = [0.0; LANES];
        for i in 0..LANES {
            let v = a[i].abs();
            // Slow enough not to follow single vibrations, which would bring the pitch back.
            let k = if v > self.env[i] { self.att * 0.4 } else { self.rel * 0.5 };
            self.env[i] += (v - self.env[i]) * k;
            // Less tilt than the buzz gets, or the top would only hiss.
            s[i] = n * self.tilt[i].min(1.9) * self.env[i];
        }
        self.sy[0].tick(&mut s);
        self.sy[1].tick(&mut s);
        s.iter().sum::<f32>() * 9.0
    }

    #[inline]
    pub fn tick(&mut self, x: f32, hz: f32, voiced: bool) -> f32 {
        self.voiced += (if voiced { 1.0 } else { 0.0 } - self.voiced) * 0.002;
        let hz = hz.clamp(40.0, 500.0);
        let c = Self::saw(&mut self.phase, hz / SR) + 0.6 * Self::saw(&mut self.phase2, hz * 1.006 / SR);
        let n = self.noise.tick();
        let mut a = [x; LANES];
        self.an[0].tick(&mut a);
        self.an[1].tick(&mut a);
        let open = 1.0 - self.voiced * 0.9;
        let mut s = [0.0; LANES];
        for i in 0..LANES {
            let v = a[i].abs();
            let k = if v > self.env[i] { self.att } else { self.rel };
            self.env[i] += (v - self.env[i]) * k;
            let hiss = open * self.quiet[i] + self.top[i];
            s[i] = (c * (1.0 - hiss) * self.tilt[i] + n * hiss * 1.6) * self.env[i];
        }
        self.sy[0].tick(&mut s);
        self.sy[1].tick(&mut s);
        s.iter().sum::<f32>() * 7.0
    }
}

#[cfg(test)]
#[path = "vocoder_reference.rs"]
mod reference;

#[cfg(test)]
mod tests {
    /// The grouped filters must sound exactly like the plain ones.
    #[test]
    fn matches_the_plain_version() {
        let (mut a, mut b) = (super::Vocoder::new(), super::reference::Vocoder::new());
        let (mut err, mut sig) = (0f64, 0f64);
        for i in 0..96_000 {
            let t = i as f32 / 48_000.0;
            let x = ((t * 130.0).fract() - 0.5) * (t * 5.0).sin().abs() * 0.4;
            let v = (t * 3.0).fract() < 0.7;
            let (p, q) = (a.tick(x, 120.0, v), b.tick(x, 120.0, v));
            err += ((p - q) as f64).powi(2);
            sig += (q as f64).powi(2);
        }
        let db = 10.0 * (err / sig).log10();
        assert!(sig > 1.0 && db < -70.0, "{db:.1} dB");
    }
}
