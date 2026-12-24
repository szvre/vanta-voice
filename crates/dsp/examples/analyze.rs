//! Pitch, formant and tone statistics of a 48 kHz speech WAV file.
use vv_dsp::pitch::PitchTracker;

pub fn read(p: &str) -> Vec<f32> {
    let mut r = hound::WavReader::open(p).expect("open");
    let s = r.spec();
    assert!(s.sample_rate == 48000 || s.sample_rate == 16000);
    let c = s.channels as usize;
    let v: Vec<f32> = match s.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|x| x.unwrap_or(0.0)).collect(),
        _ => { let k = (1i64 << (s.bits_per_sample - 1)) as f32; r.samples::<i32>().map(|x| x.expect("sample") as f32 / k).collect() }
    };
    let m: Vec<f32> = v.chunks(c).map(|f| f.iter().sum::<f32>() / c as f32).collect();
    if s.sample_rate == 48000 { return m; }
    let mut q = [vv_dsp::filter::Biquad::identity(); 4];
    for (i, b) in q.iter_mut().enumerate() { b.lowpass(7200.0, [0.51, 0.6, 0.9, 2.56][i]); }
    m.iter().flat_map(|&x| [x * 3.0, 0.0, 0.0]).map(|s| q.iter_mut().fold(s, |v, f| f.tick(v))).collect()
}

fn pct(v: &[f32], p: f32) -> f32 {
    if v.is_empty() { return 0.0; }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() - 1) as f32 * p) as usize]
}

/// Peaks of the LPC envelope below 5 kHz for one frame at 12 kHz.
fn formants(x: &[f32]) -> Vec<f32> {
    const N: usize = 14;
    let n = x.len();
    let mut w: Vec<f32> = (0..n).map(|i| {
        let e = if i > 0 { x[i] - 0.95 * x[i - 1] } else { x[i] };
        e * (0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
    }).collect();
    w[0] *= 0.5;
    let mut r = [0f64; N + 1];
    for (k, v) in r.iter_mut().enumerate() {
        *v = (0..n - k).map(|i| w[i] as f64 * w[i + k] as f64).sum();
    }
    if r[0] < 1e-6 { return vec![]; }
    r[0] *= 1.0001;
    let mut a = [0f64; N + 1];
    a[0] = 1.0;
    let mut e = r[0];
    for i in 1..=N {
        let k = -(0..i).map(|j| a[j] * r[i - j]).sum::<f64>() / e;
        let b = a;
        for j in 1..=i { a[j] = b[j] + k * b[i - j]; }
        e *= 1.0 - k * k;
    }
    let mag: Vec<f64> = (0..500).map(|i| {
        let w = std::f64::consts::PI * (i as f64 * 10.0) / 6000.0;
        let (mut re, mut im) = (0.0, 0.0);
        for (j, c) in a.iter().enumerate() { re += c * (w * j as f64).cos(); im -= c * (w * j as f64).sin(); }
        1.0 / (re * re + im * im)
    }).collect();
    (15..499).filter(|&i| mag[i] > mag[i - 1] && mag[i] >= mag[i + 1]).map(|i| i as f32 * 10.0).collect()
}

/// Median F1, F2 and F3 over the voiced parts.
pub fn formant_medians(x: &[f32]) -> [f32; 3] {
    let mut t = PitchTracker::new();
    let mut lp = [vv_dsp::filter::Biquad::identity(); 2];
    lp.iter_mut().for_each(|b| b.lowpass(5200.0, 0.707));
    let (mut d, mut fm) = (Vec::new(), [vec![], vec![], vec![]]);
    for (i, &s) in x.iter().enumerate() {
        t.push(s);
        let y = lp[0].tick(s);
        let y = lp[1].tick(y);
        if i % 4 == 0 { d.push(y); }
        if i % 480 == 479 && t.voiced && t.level > 0.006 && d.len() > 400 {
            for (k, f) in formants(&d[d.len() - 360..]).into_iter().take(3).enumerate() { fm[k].push(f); }
        }
    }
    [0, 1, 2].map(|k| pct(&fm[k], 0.5))
}

fn main() {
    for p in std::env::args().skip(1) {
        let x = read(&p);
        let mut t = PitchTracker::new();
        let mut lp = [vv_dsp::filter::Biquad::identity(); 2];
        lp.iter_mut().for_each(|b| b.lowpass(5200.0, 0.707));
        let mut d = Vec::new();
        let (mut f0, mut clar, mut fm) = (vec![], vec![], vec![vec![]; 4]);
        let (mut frames, mut voiced) = (0, 0);
        for (i, &s) in x.iter().enumerate() {
            t.push(s);
            let y = lp[0].tick(s);
            let y = lp[1].tick(y);
            if i % 4 == 0 { d.push(y); }
            if i % 480 == 479 {
                if t.level > 0.004 { frames += 1; }
                if t.voiced && t.level > 0.004 {
                    voiced += 1;
                    f0.push(t.f0);
                    clar.push(t.clarity);
                    if d.len() > 400 {
                        for (k, f) in formants(&d[d.len() - 360..]).into_iter().take(4).enumerate() { fm[k].push(f); }
                    }
                }
            }
        }
        let peak = x.iter().fold(0f32, |a, b| a.max(b.abs()));
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let semi = 12.0 * (pct(&f0, 0.9) / pct(&f0, 0.1).max(1.0)).log2();
        println!("{}", p.rsplit(['/', '\\']).next().unwrap());
        println!("  {:.1}s peak {:.2} rms {:.3} voiced {}/{}  f0 p10 {:.0} med {:.0} p90 {:.0} (range {:.1} st) clarity {:.2}",
            x.len() as f32 / 48000.0, peak, rms, voiced, frames, pct(&f0, 0.1), pct(&f0, 0.5), pct(&f0, 0.9), semi, pct(&clar, 0.5));
        println!("  formant medians {:?}", fm.iter().map(|v| pct(v, 0.5) as i32).collect::<Vec<_>>());
        let bands = [(80., 250.), (250., 500.), (500., 1000.), (1000., 2000.), (2000., 4000.), (4000., 7000.), (7000., 12000.)];
        let lv: Vec<f32> = bands.iter().map(|&(a, b)| {
            let mut q = [vv_dsp::filter::Biquad::identity(); 4];
            q[0].highpass(a, 0.541); q[1].highpass(a, 1.307); q[2].lowpass(b, 0.541); q[3].lowpass(b, 1.307);
            let e: f32 = x.iter().map(|&s| { let y = q.iter_mut().fold(s, |v, f| f.tick(v)); y * y }).sum();
            10.0 * (e / x.len() as f32 / (rms * rms)).log10()
        }).collect();
        println!("  band dB rel (80-250,-500,-1k,-2k,-4k,-7k,-12k) {:?}", lv.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
    }
}
