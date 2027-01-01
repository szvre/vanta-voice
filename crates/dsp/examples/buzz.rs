//! Does a changed voice buzz? In a real voice the air above 3 kHz differs from
//! one cycle to the next; a robotic one repeats it. buzz <man.wav> <woman.wav>...
use vv_dsp::{chain::VoiceChain, filter::Biquad, params::VoiceParams, pitch::PitchTracker};
#[path = "analyze.rs"]
#[allow(dead_code)]
mod analyze;
/// How alike neighbouring cycles are in four bands, and how unsteady the pitch is in cents
pub fn show(n: &str, x: &[f32]) {
    let bands = [(300.0f32, 1500.0f32), (1500.0, 3000.0), (3000.0, 5000.0), (5000.0, 9000.0)];
    let b: Vec<Vec<f32>> = bands.iter().map(|(lo, hi)| {
        let mut q = [Biquad::identity(); 4];
        q[0].highpass(*lo, 0.54); q[1].highpass(*lo, 1.3); q[2].lowpass(*hi, 0.54); q[3].lowpass(*hi, 1.3);
        x.iter().map(|s| q.iter_mut().fold(*s, |v, f| f.tick(v))).collect()
    }).collect();
    let mut t = PitchTracker::new();
    let (mut r, mut cnt, mut last, mut wob) = ([0f32; 4], 0f32, [0f32; 2], vec![]);
    for (i, s) in x.iter().enumerate() {
        t.push(*s);
        if i % 480 != 479 || i < 4800 || i + 2400 > x.len() { continue; }
        let f = if t.voiced && t.level > 0.01 && t.clarity > 0.8 { t.f0 } else { 0.0 };
        if f > 0.0 && last[0] > 0.0 && last[1] > 0.0 { let d = 1200.0 * ((f / last[1]).log2() - (last[1] / last[0]).log2()); if d.abs() < 300.0 { wob.push(d.abs()); } }
        last = [last[1], f];
        if f <= 0.0 { continue; }
        cnt += 1.0;
        let at = i - 1400; let p = (48000.0 / f) as usize;
        for (k, y) in b.iter().enumerate() {
            let c = |l: usize| { let (mut a, mut e, mut g) = (0f32, 1e-12f32, 1e-12f32); for j in at..at + 720 { a += y[j] * y[j + l]; e += y[j] * y[j]; g += y[j + l] * y[j + l]; } a / (e * g).sqrt() };
            r[k] += (p - p / 24..=p + p / 24).map(c).fold(-1f32, f32::max);
        }
    }
    wob.sort_by(f32::total_cmp);
    println!("{n:<30} alike: 0.3-1.5k {:.2}  1.5-3k {:.2}  3-5k {:.2}  5-9k {:.2}   pitch wobble {:4.1} cents", r[0] / cnt, r[1] / cnt, r[2] / cnt, r[3] / cnt, wob.get(wob.len() / 2).copied().unwrap_or(0.0));
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for f in &a { show(f.rsplit(['/', '\\']).next().unwrap(), &analyze::read(f)); }
    let man = analyze::read(&a[0]);
    let run = |p: VoiceParams| { let mut c = VoiceChain::new(78.0); c.set(&p); let mut y = man.clone(); y.chunks_mut(480).for_each(|b| c.process(b)); y };
    show("girl (feminine 100%)", &run(VoiceParams { feminine: 1.0, ..Default::default() }));
    show("girl, only pitch and throat", &run(VoiceParams { feminine: 1.0, feminine_soft: 0.0, feminine_chest: 0.0, ..Default::default() }));
    for b in [0.0, 1.0] { show(&format!("kid 100%, boyish {b}"), &run(VoiceParams { kid: 1.0, kid_boyish: b, ..Default::default() })); }
        show("age +6 only", &run(VoiceParams { formant: 6.0, ..Default::default() }));
}
