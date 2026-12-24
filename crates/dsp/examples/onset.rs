//! onset <48 kHz words>... : how much of a soft first sound ("h") survives noise removal and the gate, in dB
use vv_dsp::{denoise::Denoiser, dynamics::Gate};
fn main() {
    println!("{:<12} {:>6}  {}", "", "", "noise removal | + gate   (dB, at peak -12, -20, -28; room at -66 dB)");
    let (mut sum, mut n) = ([[0f32; 2]; 3], 0);
    for f in std::env::args().skip(1) {
        let x: Vec<f32> = hound::WavReader::open(&f).unwrap().samples::<i16>().map(|v| v.unwrap() as f32 / 32768.0).collect();
        let pk = x.iter().fold(0f32, |a, v| a.max(v.abs()));
        let v = x.iter().position(|v| v.abs() > pk * 0.25).unwrap();
        let (a, b) = (v.saturating_sub(6720), v.saturating_sub(600));
        let mut l = String::new();
        for (i, db) in [-12f32, -20.0, -28.0].iter().enumerate() {
            let g = 10f32.powf(db / 20.0) / pk;
            let mut r = 1u32;
            let mut y: Vec<f32> = (0..48000).map(|_| 0.0).chain(x.iter().map(|v| v * g)).chain([0.0; 9600]).map(|v| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); v + (r as f32 / u32::MAX as f32 - 0.5) * 0.0017 }).collect();
            let e = |y: &[f32], d: usize| y[48000 + a + d..48000 + b + d].iter().map(|v| v * v).sum::<f32>();
            let e0 = e(&y, 0);
            let (mut d, mut gt) = (Denoiser::default(), Gate::default());
            y.chunks_mut(480).for_each(|c| d.process(c, 0.85));
            let e1 = 10.0 * (e(&y, 960) / e0).log10();
            y.chunks_mut(480).for_each(|c| gt.process(c, -48.0));
            let e2 = 10.0 * (e(&y, 960) / e0 + 1e-9).log10();
            sum[i][0] += e1; sum[i][1] += e2;
            l += &format!("  {e1:>5.1} |{e2:>6.1}");
        }
        n += 1;
        println!("{:<12} {l}", std::path::Path::new(&f).file_stem().unwrap().to_string_lossy());
    }
    println!("average      {}", sum.map(|s| format!("  {:>5.1} |{:>6.1}", s[0] / n as f32, s[1] / n as f32)).join(""));
}
