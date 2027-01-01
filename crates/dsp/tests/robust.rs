//! Every setting of the voice editor has to survive awkward input without stalling, breaking or
//! getting dangerously loud. A stall here would freeze the live microphone.
use std::sync::mpsc::channel;
use std::time::Duration;
use vv_dsp::{chain::VoiceChain, clarity::Clarity, params::VoiceParams, pitch::PitchTracker};

fn awkward() -> Vec<f32> {
    let mut r = 9u32;
    let mut rnd = move || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as f32 / 8388608.0 - 1.0 };
    let mut x = vec![0.0; 9600];
    let mut ph = 0f32;
    // Gliding, creaking and stopping tones, then noise, clicks, a constant level and full scale.
    for i in 0..96_000 {
        let t = i as f32 / 48_000.0;
        let hz = 60.0 + 260.0 * (0.5 + 0.5 * (t * 9.0).sin()) + if i % 7000 < 900 { 25.0 * rnd() } else { 0.0 };
        ph = (ph + hz / 48_000.0).fract();
        let gate = if i % 11_000 < 8_000 { 1.0 } else { 0.004 };
        x.push(((1.0 - ph).powi(6) - 0.14) * 0.6 * gate + 0.02 * rnd());
    }
    x.extend((0..12_000).map(|_| rnd() * 0.5));
    x.extend((0..12_000).map(|i| if i % 1777 == 0 { 1.0 } else { 0.0 }));
    x.extend([0.5; 6_000]);
    x.extend((0..12_000).map(|i| if (i / 160) % 2 == 0 { 1.0 } else { -1.0 }));
    x.extend([f32::NAN, f32::INFINITY]);
    x.extend([0.0; 9_600]);
    x
}

#[test]
fn no_setting_stalls_or_breaks() {
    let x = awkward();
    let d = VoiceParams::default();
    let mut all: Vec<(String, VoiceParams)> = vec![("natural".into(), d)];
    for p in [-24.0, -12.0, -3.0, 0.5, 7.0, 24.0] {
        all.push((format!("pitch {p}"), VoiceParams { pitch: p, ..d }));
    }
    for v in [-7.0, 4.0, 12.0] {
        all.push((format!("age {v}"), VoiceParams { formant: v, ..d }));
    }
    for hz in [60.0, 120.0, 400.0] {
        all.push((format!("aim {hz}"), VoiceParams { target_hz: hz, intonation: 0.0, pitch_snap: 1.0, ..d }));
    }
    all.push(("robot".into(), VoiceParams { robot: 1.0, robot_hz: 110.0, ring: 1.0, distortion: 1.0, ..d }));
    all.push(("radio".into(), VoiceParams { radio: 1.0, radio_noise: 1.0, squelch: true, compression: 1.0, de_ess: 1.0, ..d }));
    all.push(("space".into(), VoiceParams { echo: 1.0, reverb: 1.0, reverb_size: 1.0, chorus: 1.0, echo_ms: 20.0, ..d }));
    all.push(("throat".into(), VoiceParams { breath: 1.0, roughness: 1.0, tremor: 1.0, layer1: 1.0, layer2: 1.0, ..d }));
    all.push(("moving".into(), VoiceParams { wobble: 1.0, wobble_hz: 20.0, wah: 1.0, wah_hz: 8.0, flanger: 1.0, tremor: 1.0, tremor_hz: 14.0, ..d }));
    all.push(("broken".into(), VoiceParams { crush: 1.0, crush_rate: 1.0, dropout: 1.0, stutter: 1.0, stutter_ms: 220.0, ..d }));
    all.push(("wet".into(), VoiceParams { whisper: 1.0, nasal: 1.0, underwater: 1.0, echo: 1.0, echo_repeats: 1.0, echo_ms: 20.0, ..d }));
    for v in [0.01, 1.0] {
        all.push((format!("feminine {v}"), VoiceParams { feminine: v, feminine_hz: 280.0, feminine_size: 1.0, feminine_melody: 1.0, feminine_soft: 1.0, feminine_chest: 1.0, ..d }));
        all.push((format!("kid {v}"), VoiceParams { kid: v, kid_hz: 380.0, kid_size: 1.0, kid_lively: 1.0, kid_boyish: 1.0, ..d }));
    }
    for db in [-15.0, 15.0] {
        all.push((format!("tone {db}"), VoiceParams { bass: db, warmth: db, tone: db, brightness: db, treble: db, resonance: db, eq: [db; 8], output: -12.0, ..d }));
    }
    let (tx, rx) = channel();
    let n = all.len();
    for part in all.chunks(n.div_ceil(4)) {
        let (part, x, tx) = (part.to_vec(), x.clone(), tx.clone());
        std::thread::spawn(move || {
            for (name, p) in part {
                let mut c = VoiceChain::new(78.0);
                c.set(&p);
                let mut y = x.clone();
                // Uneven block sizes, as real devices deliver them.
                let (mut at, mut k) = (0, 0);
                while at < y.len() {
                    let len = [480, 128, 441, 37][k % 4].min(y.len() - at);
                    c.process(&mut y[at..at + len]);
                    at += len;
                    k += 1;
                }
                let top = y.iter().fold(0f32, |a, s| if s.is_finite() { a.max(s.abs()) } else { f32::MAX });
                tx.send((name, top)).unwrap();
            }
        });
    }
    for _ in 0..n {
        let (name, top) = rx.recv_timeout(Duration::from_secs(20)).expect("a setting got stuck");
        assert!(top < 25.0, "{name} produced broken audio, up to {top}");
    }
}

/// A buzz with the overtones of a voice
fn buzz(hz: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| (1..20).map(|k| (i as f32 * hz * k as f32 / 48_000.0 * std::f32::consts::TAU).sin() / k as f32).sum::<f32>() * 0.12).collect()
}
fn pitch_of(x: &[f32]) -> f32 {
    let mut t = PitchTracker::new();
    let mut v = vec![];
    for (i, s) in x.iter().enumerate() {
        t.push(*s);
        if i > 24_000 && i % 480 == 0 && t.voiced {
            v.push(t.f0);
        }
    }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

#[test]
fn pitch_moves_by_the_chosen_steps() {
    for p in [-12.0, -5.0, 4.0, 12.0f32] {
        let mut c = VoiceChain::new(78.0);
        c.set(&VoiceParams { pitch: p, ..Default::default() });
        let mut y = buzz(140.0, 96_000);
        c.process(&mut y);
        let off = 12.0 * (pitch_of(&y) / (140.0 * 2f32.powf(p / 12.0))).log2();
        assert!(off.abs() < 0.3, "{p}: {off} semitones off");
    }
}

#[test]
fn feminine_goes_part_or_all_of_the_way() {
    let to = |from: f32, f: f32| {
        let mut c = VoiceChain::new(78.0);
        c.set(&VoiceParams { feminine: f, ..Default::default() });
        // The average pitch of the speaker is learned first.
        let mut y = buzz(from, 288_000);
        c.process(&mut y);
        pitch_of(&y[192_000..])
    };
    let (half, all, woman) = (to(110.0, 0.5), to(110.0, 1.0), to(200.0, 1.0));
    assert!((140.0..165.0).contains(&half), "half {half}");
    assert!((195.0..215.0).contains(&all), "all {all}");
    assert!((195.0..215.0).contains(&woman), "woman {woman}");
}

#[test]
fn a_kid_gets_the_pitch_that_was_asked_for() {
    for hz in [230.0, 300.0] {
        let mut c = VoiceChain::new(78.0);
        c.set(&VoiceParams { kid: 1.0, kid_hz: hz, ..Default::default() });
        let mut y = buzz(110.0, 288_000);
        c.process(&mut y);
        let p = pitch_of(&y[192_000..]);
        assert!((p / hz - 1.0).abs() < 0.06, "{hz}: {p}");
    }
}

#[test]
fn without_a_change_the_voice_is_untouched() {
    let mut c = VoiceChain::new(78.0);
    let x = buzz(140.0, 48_000);
    let mut y = x.clone();
    c.process(&mut y);
    c.set(&VoiceParams::default());
    let off = |y: &[f32]| x.iter().zip(y).fold(0f32, |a, (p, q)| a.max((p - q).abs()));
    assert!(off(&y) < 0.02 && c.latency_samples() == 0, "{}", off(&y));
    // Also again after it was switched off
    c.set(&VoiceParams { pitch: 5.0, ..Default::default() });
    c.process(&mut y);
    c.set(&VoiceParams::default());
    c.process(&mut y);
    let mut y = x.clone();
    c.process(&mut y);
    assert!(off(&y) < 0.02, "{}", off(&y));
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// Every added effect is clearly heard, keeps the loudness, and leaves
/// nothing behind when it is switched off again.
#[test]
fn added_effects_work_and_switch_off() {
    let d = VoiceParams::default();
    let x = buzz(140.0, 144_000);
    for (name, p) in [
        ("whisper", VoiceParams { whisper: 1.0, ..d }), ("nasal", VoiceParams { nasal: 1.0, ..d }), ("crush", VoiceParams { crush: 1.0, ..d }),
        ("crush rate", VoiceParams { crush_rate: 1.0, ..d }), ("wobble", VoiceParams { wobble: 1.0, ..d }), ("wah", VoiceParams { wah: 1.0, ..d }),
        ("flanger", VoiceParams { flanger: 1.0, ..d }), ("underwater", VoiceParams { underwater: 1.0, ..d }), ("dropout", VoiceParams { dropout: 1.0, ..d }),
        ("stutter", VoiceParams { stutter: 1.0, ..d }),
    ] {
        let mut c = VoiceChain::new(78.0);
        c.set(&p);
        let mut y = x.clone();
        c.process(&mut y);
        let (a, b) = (rms(&x[48_000..]), rms(&y[48_000..]));
        let diff: Vec<f32> = x.iter().zip(&y).map(|(p, q)| p - q).collect();
        println!("{name}: level {:+.1} dB, difference {:+.1} dB", 20.0 * (b / a).log10(), 20.0 * (rms(&diff[48_000..]) / a).log10());
        assert!(b / a > 0.3 && b / a < 1.8, "{name}: level {}", b / a);
        assert!(rms(&diff[48_000..]) > a * 0.1, "{name} does nothing");
        c.set(&d);
        let mut y = x.clone();
        c.process(&mut y);
        c.process(&mut y.clone());
        let mut y = x.clone();
        c.process(&mut y);
        let off = x.iter().zip(&y).fold(0f32, |a, (p, q)| a.max((p - q).abs()));
        assert!(off < 0.02, "{name} leaves {off}");
    }
}

#[test]
fn clear_voice_stays_in_bounds() {
    let mut c = Clarity::default();
    let mut y = awkward();
    y.chunks_mut(441).for_each(|b| c.process(b));
    assert!(y.iter().all(|s| s.is_finite() && s.abs() < 8.0));
    assert!(c.gain.iter().all(|g| (0.0..=10.0).contains(g)), "{:?}", c.gain);
}
