//! Does a man still shine through the feminine setting? girl <man.wav> <woman.wav>...
//! Pitch range, share of low dips, formants, and original pitch leaking through.
use vv_dsp::{chain::VoiceChain, params::VoiceParams, pitch::PitchTracker};
#[path = "analyze.rs"]
#[allow(dead_code)]
mod analyze;
fn show(n: &str, x: &[f32]) {
    let mut t = PitchTracker::new(); let mut f = vec![];
    for (i, s) in x.iter().enumerate() { t.push(*s); if i % 480 == 479 && t.voiced && t.level > 0.006 { f.push(t.f0); } }
    f.sort_by(f32::total_cmp); let p = |q: f32| f[((f.len() - 1) as f32 * q) as usize]; let mid = p(0.5);
    let low = f.iter().filter(|v| **v < 155.0).count() as f32 / f.len() as f32 * 100.0;
    let fm = analyze::formant_medians(x);
    println!("{n:<26} pitch {:3.0}  low end {:3.0} ({:+.1} st)  below 155 Hz {low:4.1}%   F1 {:4.0}  F2 {:4.0}  F3 {:4.0}", mid, p(0.05), 12.0 * (p(0.05) / mid).log2(), fm[0], fm[1], fm[2]);
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for f in &a { show(f.rsplit(['/', '\\']).next().unwrap(), &analyze::read(f)); }
    let run = |x: &[f32], p: &VoiceParams| { let mut c = VoiceChain::new(78.0); c.set(p); let mut y = x.to_vec(); y.chunks_mut(480).for_each(|b| c.process(b)); y };
    let man = analyze::read(&a[0]);
    // The same man speaking higher, as many younger men do.
    for (n, st) in [("same pitch", 0.0f32), ("speaks 3 steps higher", 3.0), ("speaks 5 steps higher", 5.0)] {
        let x = if st > 0.0 { run(&man, &VoiceParams { pitch: st, ..Default::default() }) } else { man.clone() };
        println!("{n}"); show("  himself", &x);
        for f in [0.5, 0.8, 1.0] { show(&format!("  {:.0}%", f * 100.0), &run(&x, &VoiceParams { feminine: f, ..Default::default() })); }
    }
    for h in [225.0, 265.0, 320.0] { show(&format!("kid at {h} Hz"), &run(&man, &VoiceParams { kid: 1.0, kid_hz: h, ..Default::default() })); }
    // A woman should stay as she is.
    for w in &a[1..] { show("a woman at 100%", &run(&analyze::read(w), &VoiceParams { feminine: 1.0, ..Default::default() })); }
}
