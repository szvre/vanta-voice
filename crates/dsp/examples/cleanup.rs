//! How much noise and echo is removed, using real speech.
use vv_dsp::{aec::EchoCanceller, denoise::Denoiser, filter::{Biquad, Noise}};
#[path = "analyze.rs"]
#[allow(dead_code)]
mod analyze;
fn e(x: &[f32]) -> f32 { x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32 }
fn d(a: f32, b: f32) -> f32 { 10.0 * (a / b.max(1e-14)).log10() }
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let near = analyze::read(&a[0]);
    let far = analyze::read(&a[1]);
    let n = 48000 * 11;
    let mut lp = Biquad::identity(); lp.lowpass(700.0, 0.5);
    let mut nz = Noise::new(8);
    let kinds: [(&str, Vec<f32>); 4] = [
        ("white", (0..n).map(|_| nz.tick() * 0.02).collect()),
        ("fan", (0..n).map(|_| lp.tick(nz.tick()) * 0.12).collect()),
        ("hum", (0..n).map(|i| ((i as f32 * 0.00654498).sin() + 0.5 * (i as f32 * 0.01963495).sin()) * 0.015).collect()),
        ("keys", (0..n).map(|i| if i % 9600 < 700 { nz.tick() * 0.15 * (-((i % 9600) as f32) / 150.0).exp() } else { 0.0 }).collect()),
    ];
    for (k, ns) in &kinds {
        let run = |x: &[f32]| { let mut y = x.to_vec(); let mut s = Denoiser::default(); y.chunks_mut(480).for_each(|c| s.process(c, 1.0)); y };
        let only = run(ns);
        let mixed: Vec<f32> = ns.iter().zip(&near).map(|(a, b)| a + b).collect();
        let m = run(&mixed);
        // Pauses in the speech show what is left of the noise while talking.
        let (mut pn, mut po, mut c) = (0.0, 0.0, 0);
        for i in (0..n - 2400).step_by(2400) {
            if e(&near[i..i + 2400]) < 1e-7 { pn += e(&ns[i..i + 2400]); po += e(&m[i + 960..i + 2400]); c += 1; }
        }
        println!("{k:<6} level {:.0} dB  noise alone -{:.1} dB  in {c} pauses -{:.1} dB  speech kept {:.1} dB", d(e(ns), 1.0), d(e(&ns[n / 2..]), e(&only[n / 2..])), d(pn, po), d(e(&m), e(&near[..n])));
    }
    let mut nz = Noise::new(3);
    let ir: Vec<f32> = (0..2400).step_by(3).map(|i| nz.tick() * (-(i as f32) / 500.0).exp() * 0.08 + if i == 0 { 0.4 } else { 0.0 }).collect();
    for (k, far) in [("speech", far[..n].to_vec()), ("white", (0..n).map(|_| nz.tick() * 0.1).collect::<Vec<_>>())] {
        let echo: Vec<f32> = (0..n).map(|i| ir.iter().enumerate().map(|(j, h)| if i >= 1680 + j * 3 { far[i - 1680 - j * 3] * h } else { 0.0 }).sum()).collect();
        let run = |talk: f32| { let mut m: Vec<f32> = echo.iter().zip(&near).map(|(a, b)| a + b * talk).collect(); let mut a = EchoCanceller::default(); m.chunks_mut(480).zip(far.chunks(480)).for_each(|(c, f)| a.process(c, f)); m };
        let o = run(0.0);
        let sec: Vec<String> = (0..11).map(|s| format!("{:.0}", d(e(&echo[s * 48000..(s + 1) * 48000]), e(&o[s * 48000..(s + 1) * 48000])))).collect();
        println!("echo of {k:<6} removed per second (dB): {}   talker kept {:.1} dB", sec.join(" "), d(e(&run(1.0)[n / 2..]), e(&near[n / 2..n])));
    }
}
