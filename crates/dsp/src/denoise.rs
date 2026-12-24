use nnnoiseless::DenoiseState;
use std::collections::VecDeque;

/// Neural background noise removal (RNNoise). Works in 10 ms frames and
/// accepts any block size.
pub struct Denoiser {
    st: Box<DenoiseState<'static>>,
    inp: Vec<f32>,
    out: VecDeque<f32>,
    dry: [f32; 480],
    prev: [f32; 480],
    pub speech: f32,
}

impl Default for Denoiser {
    fn default() -> Self {
        let mut out = VecDeque::with_capacity(2048);
        out.extend([0.0; 480]);
        Self { st: DenoiseState::new(), inp: Vec::with_capacity(960), out, dry: [0.0; 480], prev: [0.0; 480], speech: 0.0 }
    }
}

impl Denoiser {
    pub fn process(&mut self, x: &mut [f32], amount: f32) {
        for s in x.iter_mut() {
            self.inp.push(*s * 32767.0);
            if self.inp.len() == 480 {
                let mut o = [0f32; 480];
                self.speech = self.st.process_frame(&mut o, &self.inp);
                // The network answers one frame late; line the dry signal up with it.
                self.dry.copy_from_slice(&self.inp);
                for i in 0..480 {
                    self.out.push_back((o[i] * amount + self.prev[i] * (1.0 - amount)) / 32767.0);
                }
                self.prev = self.dry;
                self.inp.clear();
            }
            *s = self.out.pop_front().unwrap_or(0.0);
        }
    }
}
