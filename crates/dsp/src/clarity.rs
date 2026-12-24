//! Opens up a dull microphone. It listens to the balance between the body, the
//! presence and the air of the voice, and slowly lifts whatever is missing
//! compared to a normal close voice. A microphone that is already clear is left alone.
use crate::filter::Biquad;
use crate::SR;

const HOP: usize = 960; // 20 ms
/// Presence and air of a clear voice, in dB below its body
const WANT: [f32; 2] = [-9.0, -11.0];
const MOST: [f32; 2] = [7.0, 10.0];

pub struct Clarity {
    split: [[Biquad; 2]; 3],
    sum: [f32; 3],
    avg: [f32; 3],
    top: f32,
    n: usize,
    heard: u32,
    pub gain: [f32; 2],
    set: [f32; 2],
    eq: [Biquad; 2],
}

impl Default for Clarity {
    fn default() -> Self {
        let edges = [(250.0, 1200.0), (1200.0, 3500.0), (3500.0, 7500.0)];
        Self {
            split: edges.map(|(lo, hi)| {
                let mut q = [Biquad::identity(); 2];
                q[0].highpass(lo, 0.707);
                q[1].lowpass(hi, 0.707);
                q
            }),
            sum: [0.0; 3],
            avg: [0.0; 3],
            top: 0.0,
            n: 0,
            heard: 0,
            gain: [0.0; 2],
            set: [0.0; 2],
            eq: [Biquad::identity(); 2],
        }
    }
}

impl Clarity {
    pub fn process(&mut self, x: &mut [f32]) {
        for s in x {
            if !s.is_finite() {
                *s = 0.0;
            }
            for (q, e) in self.split.iter_mut().zip(&mut self.sum) {
                let v = q[0].tick(*s);
                let v = q[1].tick(v);
                *e += v * v;
            }
            self.n += 1;
            if self.n == HOP {
                self.n = 0;
                self.learn();
            }
            let v = self.eq[0].tick(*s);
            *s = self.eq[1].tick(v);
        }
    }

    fn learn(&mut self) {
        let e = std::mem::take(&mut self.sum);
        let all = e[0] + e[1] + e[2];
        self.top = (self.top * 0.9995).max(all);
        // Pauses and room noise say nothing about the microphone.
        if all < self.top * 0.003 || all < HOP as f32 * 2e-6 {
            return;
        }
        self.heard = (self.heard + 1).min(200);
        let k = 1.0 / self.heard as f32;
        for (a, v) in self.avg.iter_mut().zip(e) {
            *a += (v - *a) * k;
        }
        // The first second of talking is too little to judge.
        if self.heard < 50 {
            return;
        }
        for i in 0..2 {
            let now = 10.0 * ((self.avg[i + 1] + 1e-9) / (self.avg[0] + 1e-9)).log10();
            let want = (WANT[i] - now).clamp(0.0, MOST[i]);
            self.gain[i] += (want - self.gain[i]) * 0.02;
        }
        if (0..2).any(|i| (self.gain[i] - self.set[i]).abs() > 0.1) {
            self.set = self.gain;
            self.eq[0].peak(2300.0, 0.7, self.gain[0]);
            // The presence peak reaches into the air band, so the shelf adds only the rest.
            self.eq[1].high_shelf(4200.0, (self.gain[1] - self.gain[0] * 0.35).max(0.0));
        }
    }

    pub fn seconds_heard(&self) -> f32 {
        self.heard as f32 * HOP as f32 / SR
    }
}
