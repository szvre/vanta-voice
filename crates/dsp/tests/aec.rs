use vv_dsp::{aec::EchoCanceller, denoise::Denoiser, filter::Noise};

fn speechish(n: usize, seed: u32, f0: f32) -> Vec<f32> {
    // Buzz with moving formants and pauses: enough structure to behave like talk.
    let mut nz = Noise::new(seed);
    let (mut ph, mut a, mut b) = (0f32, [0f32; 2], [0f32; 2]);
    (0..n).map(|i| {
        let t = i as f32 / 48000.0;
        let on = (t * 2.1 + seed as f32).sin() > -0.3;
        ph = (ph + f0 * (1.0 + 0.1 * (t * 3.0).sin()) / 48000.0).fract();
        let pulse = if ph < 0.05 { 1.0 } else { -0.05 };
        let src = if on { pulse + nz.tick() * 0.04 } else { 0.0 };
        let r = |s: &mut [f32; 2], f: f32| {
            let w = std::f32::consts::TAU * f / 48000.0;
            let y = src + 2.0 * 0.985 * w.cos() * s[0] - 0.985 * 0.985 * s[1];
            s[1] = s[0];
            s[0] = y;
            y
        };
        (r(&mut a, 500.0 + 200.0 * (t * 4.0).sin()) + r(&mut b, 1600.0 + 500.0 * (t * 5.0).cos())) * 0.02
    }).collect()
}

fn e(x: &[f32]) -> f32 { x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32 }

#[test]
fn removes_echo_and_keeps_the_talker() {
    let n = 48000 * 10;
    let far = speechish(n, 5, 210.0);
    let near = speechish(n, 9, 115.0);
    // Room: 35 ms delay and a decaying tail
    let mut nz = Noise::new(3);
    let ir: Vec<f32> = (0..2400).map(|i| nz.tick() * (-(i as f32) / 500.0).exp() * 0.08 + if i == 0 { 0.4 } else { 0.0 }).collect();
    let echo: Vec<f32> = (0..n).map(|i| ir.iter().step_by(3).enumerate().map(|(k, h)| if i >= 1680 + k * 3 { far[i - 1680 - k * 3] * h } else { 0.0 }).sum()).collect();
    let run = |with_near: bool| {
        let mut m: Vec<f32> = (0..n).map(|i| echo[i] + if with_near { near[i] } else { 0.0 }).collect();
        let mut a = EchoCanceller::default();
        for (c, f) in m.chunks_mut(480).zip(far.chunks(480)) { a.process(c, f); }
        m
    };
    let half = n / 2;
    let only = run(false);
    let erle = 10.0 * (e(&echo[half..]) / e(&only[half..])).log10();
    let both = run(true);
    let keep = 10.0 * (e(&both[half..]) / e(&near[half..])).log10();
    println!("echo reduced by {erle:.1} dB, talker level change {keep:.1} dB");
    assert!(erle > 15.0, "only {erle:.1} dB");
    assert!(keep.abs() < 3.5, "talker changed by {keep:.1} dB");
}

#[test]
fn denoiser_quietens_noise() {
    let mut nz = Noise::new(8);
    let mut lp = vv_dsp::filter::Biquad::identity();
    lp.lowpass(700.0, 0.5);
    let mut x: Vec<f32> = (0..48000 * 4).map(|_| lp.tick(nz.tick()) * 0.12).collect();
    let before = e(&x);
    let mut d = Denoiser::default();
    for c in x.chunks_mut(333) { d.process(c, 1.0); }
    let r = 10.0 * (before / e(&x[96000..]).max(1e-12)).log10();
    println!("noise reduced by {r:.1} dB");
    assert!(r > 15.0);
}
