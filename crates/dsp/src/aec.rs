//! Echo canceller: a partitioned frequency-domain adaptive filter learns the
//! path from the loudspeakers to the microphone, subtracts it, and turns down
//! what is left over.
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

const N: usize = 256;
const F: usize = N * 2;
const BINS: usize = N + 1;
const PRE: f32 = 0.9;
const PARTS: usize = 30; // 160 ms

pub struct EchoCanceller {
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    x: Vec<[Complex32; BINS]>,
    w: Vec<[Complex32; BINS]>,
    at: usize,
    xt: [f32; F],
    pow: [f32; BINS],
    syy: [f32; BINS],
    see: [f32; BINS],
    gain: [f32; BINS],
    tail: [f32; N],
    prev_e: [f32; N],
    mic: Vec<f32>,
    far: Vec<f32>,
    out: std::collections::VecDeque<f32>,
    g: Vec<[Complex32; BINS]>,
    scr: Vec<Complex32>,
    win: [f32; F],
    adapted: f32,
    my: [f32; BINS],
    me: [f32; BINS],
    pey: f32,
    pyy: f32,
    leak: f32,
    bad: u32,
    pm: f32,
    pf: f32,
    de: f32,
}

impl Default for EchoCanceller {
    fn default() -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (p.plan_fft_forward(F), p.plan_fft_inverse(F));
        let z = Complex32::new(0.0, 0.0);
        let scr = vec![z; fwd.get_scratch_len().max(inv.get_scratch_len())];
        let mut out = std::collections::VecDeque::with_capacity(4096);
        out.extend([0.0; N]);
        Self {
            fwd,
            inv,
            x: vec![[z; BINS]; PARTS],
            w: vec![[z; BINS]; PARTS],
            at: 0,
            xt: [0.0; F],
            pow: [1e-3; BINS],
            syy: [0.0; BINS],
            see: [1e-6; BINS],
            gain: [1.0; BINS],
            tail: [0.0; N],
            prev_e: [0.0; N],
            mic: Vec::with_capacity(N),
            far: Vec::with_capacity(N),
            out,
            g: vec![[z; BINS]; PARTS],
            scr,
            win: std::array::from_fn(|i| (std::f32::consts::PI * (i as f32 + 0.5) / F as f32).sin()),
            adapted: 0.0,
            my: [0.0; BINS],
            me: [0.0; BINS],
            pey: 0.0,
            pyy: 0.0,
            leak: 0.5,
            bad: 0,
            pm: 0.0,
            pf: 0.0,
            de: 0.0,
        }
    }
}

impl EchoCanceller {
    pub fn process(&mut self, mic: &mut [f32], far: &[f32]) {
        for (m, f) in mic.iter_mut().zip(far) {
            // Pre-emphasis evens out the spectrum of speech, so loud lows cannot
            // leak into the quiet highs and upset them. Undone on the way out.
            self.mic.push(*m - PRE * self.pm);
            self.far.push(*f - PRE * self.pf);
            self.pm = *m;
            self.pf = *f;
            if self.mic.len() == N {
                self.block();
                self.mic.clear();
                self.far.clear();
            }
            self.de = self.out.pop_front().unwrap_or(0.0) + PRE * self.de;
            *m = self.de;
        }
    }

    fn fft(&mut self, t: &mut [f32; F]) -> [Complex32; BINS] {
        let mut o = [Complex32::new(0.0, 0.0); BINS];
        let _ = self.fwd.process_with_scratch(t, &mut o, &mut self.scr);
        o
    }

    fn ifft(&mut self, s: &mut [Complex32; BINS]) -> [f32; F] {
        s[0].im = 0.0;
        s[BINS - 1].im = 0.0;
        let mut t = [0f32; F];
        let _ = self.inv.process_with_scratch(s, &mut t, &mut self.scr);
        t.iter_mut().for_each(|v| *v /= F as f32);
        t
    }

    fn block(&mut self) {
        self.xt.copy_within(N.., 0);
        self.xt[N..].copy_from_slice(&self.far);
        let mut t = self.xt;
        let xf = self.fft(&mut t);
        self.at = (self.at + PARTS - 1) % PARTS;
        self.x[self.at] = xf;
        let far_e = self.far.iter().map(|v| v * v).sum::<f32>() / N as f32;

        let mut y = [Complex32::new(0.0, 0.0); BINS];
        for p in 0..PARTS {
            let x = &self.x[(self.at + p) % PARTS];
            for ((y, a), b) in y.iter_mut().zip(x).zip(&self.w[p]) {
                *y += a * b;
            }
        }
        let yt = self.ifft(&mut y);
        let mut e = [0f32; N];
        for i in 0..N {
            e[i] = self.mic[i] - yt[N + i];
        }
        let mic_e = self.mic.iter().map(|v| v * v).sum::<f32>();
        let err_e = e.iter().map(|v| v * v).sum::<f32>();
        let mut clean = e;
        let worse = err_e > mic_e * 2.0 + 1e-6;
        self.bad = if worse { self.bad + 1 } else { self.bad.saturating_sub(2) };
        if worse {
            // Never let the filter add sound that was not there.
            clean.copy_from_slice(&self.mic);
        }
        if self.bad > 40 {
            // Worse for a fifth of a second: the path has changed, start again.
            self.w.iter_mut().for_each(|w| w.fill(Complex32::new(0.0, 0.0)));
            self.adapted = 0.0;
            self.bad = 0;
        }
        let mut t = [0f32; F];
        t[N..].copy_from_slice(&e);
        let ef = self.fft(&mut t);
        let mut t = [0f32; F];
        t[N..].copy_from_slice(&yt[N..]);
        let yf = self.fft(&mut t);

        // Envelope correlation between echo estimate and error tells how much echo
        // still leaks through, which separates "not learned yet" from "user talks".
        let (mut pey, mut pyy) = (0f32, 0f32);
        let (mut sxx, mut ssee, mut ssyy) = (0f32, 1e-9f32, 1e-9f32);
        for k in 0..BINS {
            let (ye, ee) = (yf[k].norm_sqr(), ef[k].norm_sqr());
            let (dy, de) = (ye - self.my[k], ee - self.me[k]);
            pey += dy * de;
            pyy += dy * dy;
            self.my[k] += dy * 0.05;
            self.me[k] += de * 0.05;
            self.syy[k] = self.syy[k] * 0.7 + ye * 0.3;
            self.see[k] = self.see[k] * 0.7 + ee * 0.3;
            self.pow[k] = (0..PARTS).map(|p| self.x[p][k].norm_sqr()).sum::<f32>();
            sxx += self.pow[k] / PARTS as f32;
            ssee += ee;
            ssyy += ye;
        }
        let b = (0.3 * ssyy / ssee).min(0.03);
        self.pey += (pey - self.pey) * b;
        self.pyy += (pyy - self.pyy) * b;
        self.leak = (self.pey / (self.pyy + 1e-12)).clamp(0.005, 1.0);
        if far_e > 1e-7 {
            let start = 0.6 * (sxx / ssee).min(1.0);
            if self.adapted < 1.0 {
                self.adapted += start * 0.012;
            }
            let early = self.adapted < 1.0;
            let rer = (3.0 * self.leak * ssyy / ssee).min(0.5);
            let floor = sxx * PARTS as f32 / BINS as f32 * 0.002 + 1e-4;
            let mut mu = [0f32; BINS];
            for k in 0..BINS {
                let r = (self.leak * self.syy[k] / (self.see[k] + 1e-9)).min(0.5);
                let m = if early { start } else { 0.7 * r + 0.3 * rer };
                mu[k] = m / (self.pow[k] + floor);
            }
            let mut yg = [Complex32::new(0.0, 0.0); BINS];
            for p in 0..PARTS {
                let i = (self.at + p) % PARTS;
                let mut s: [Complex32; BINS] = std::array::from_fn(|k| self.x[i][k].conj() * ef[k] * mu[k]);
                // Keep each partition causal.
                let mut t = self.ifft(&mut s);
                t[N..].fill(0.0);
                self.g[p] = self.fft(&mut t);
                for k in 0..BINS {
                    yg[k] += self.x[i][k] * self.g[p][k];
                }
            }
            // Exact line search: go as far along this direction as reduces the
            // error, never further. Tonal voices would overshoot otherwise.
            let t = self.ifft(&mut yg);
            let (mut num, mut den) = (0f32, 1e-9f32);
            for i in 0..N {
                num += e[i] * t[N + i];
                den += t[N + i] * t[N + i];
            }
            let a = (num / den).clamp(0.0, 1.0);
            for (w, g) in self.w.iter_mut().flatten().zip(self.g.iter().flatten()) {
                *w += g * a;
            }
        }

        // Residual echo suppression on overlapping windows.
        let mut t = [0f32; F];
        for i in 0..N {
            t[i] = self.prev_e[i] * self.win[i];
            t[N + i] = clean[i] * self.win[N + i];
        }
        self.prev_e = clean;
        let mut s = self.fft(&mut t);
        for k in 0..BINS {
            let left = (self.leak * 5.0).clamp(0.3, 1.0) * self.syy[k];
            let g = (self.see[k] / (self.see[k] + 4.0 * left + 1e-9)).max(0.03);
            let c = if g < self.gain[k] { 0.6 } else { 0.25 };
            self.gain[k] += (g - self.gain[k]) * c;
            s[k] *= self.gain[k];
        }
        let t = self.ifft(&mut s);
        for i in 0..N {
            self.out.push_back(self.tail[i] + t[i] * self.win[i]);
            self.tail[i] = t[N + i] * self.win[N + i];
        }
    }
}
