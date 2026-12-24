//! render <in.wav> <out dir> name '<params json>' [name json]...
use std::time::Instant;
use vv_dsp::{chain::VoiceChain, dynamics::Limiter, params::VoiceParams};
#[path = "analyze.rs"]
#[allow(dead_code)]
mod analyze;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let x = analyze::read(&a[0]);
    for c in a[2..].chunks(2) {
        let p: VoiceParams = serde_json::from_str(&c[1]).expect("json");
        let mut v = VoiceChain::new(75.0);
        v.set(&p);
        let mut lim = Limiter::default();
        let mut y = x.clone();
        let t = Instant::now();
        let mut worst = 0.0f64;
        for b in y.chunks_mut(480) {
            let s = Instant::now();
            v.process(b);
            b.iter_mut().for_each(|s| *s = lim.tick(*s));
            worst = worst.max(s.elapsed().as_secs_f64());
        }
        let el = t.elapsed().as_secs_f64();
        let jump = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        println!("{:<10} {:.2}% of one core, worst 10 ms block {:.0} us, latency {:.1} ms, biggest step {:.2}",
            c[0], el / (x.len() as f64 / 48000.0) * 100.0, worst * 1e6, v.latency_samples() as f32 / 48.0, jump);
        let mut w = hound::WavWriter::create(format!("{}/{}.wav", a[1], c[0]), hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int }).unwrap();
        y.iter().for_each(|s| w.write_sample((s * 32767.0) as i16).unwrap());
        w.finalize().unwrap();
    }
}
