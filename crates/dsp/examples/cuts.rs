//! How much speech do noise removal and the gate swallow? cuts <speech.wav>...
use vv_dsp::{clarity::Clarity, denoise::Denoiser, dynamics::Gate, db};
#[path = "analyze.rs"]
#[allow(dead_code)]
mod analyze;
fn main() {
    let mut r = 1u32;
    let mut hiss = move || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as f32 / 8388608.0 - 1.0 };
    for f in std::env::args().skip(1) {
        let x = analyze::read(&f);
        let pk = x.iter().fold(0f32, |a, b| a.max(b.abs()));
        print!("{:<14}", f.rsplit(['/', '\\']).next().unwrap());
        for peak in [-8.0f32, -20.0, -30.0] {
            let k = db(peak) / pk;
            let clean: Vec<f32> = x.iter().map(|v| v * k).collect();
            let mut y: Vec<f32> = clean.iter().map(|v| v + hiss() * db(-66.0)).collect();
            let (mut d, mut c, mut g) = (Denoiser::default(), Clarity::default(), Gate::default());
            let mut after_d = vec![];
            for b in y.chunks_mut(480) { d.process(b, 0.85); after_d.extend_from_slice(b); c.process(b); g.process(b, -48.0); }
            let e = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
            // Speech is everything within 35 dB of the loudest moment.
            let top = clean.chunks(480).map(e).fold(0f32, f32::max);
            let (mut n, mut by_gate, mut by_noise) = (0, 0, 0);
            let mut i = 48000;
            while i + 1440 < x.len() {
                let a = e(&clean[i..i + 480]);
                if a > top * db(-35.0).powi(2) {
                    n += 1;
                    let (p, q) = (e(&after_d[i + 960..i + 1440]), e(&y[i + 960..i + 1440]));
                    if p < a * 0.1 { by_noise += 1; }
                    if q < p * 0.1 { by_gate += 1; }
                }
                i += 480;
            }
            print!("  peak {peak} dB: lost to noise removal {:4.1}%, to the gate {:4.1}%", by_noise as f32 * 100.0 / n as f32, by_gate as f32 * 100.0 / n as f32);
        }
        println!();
    }
}
