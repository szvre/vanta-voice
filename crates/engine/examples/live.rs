//! Live test on the real devices of this PC: plays a known signal through the
//! soundboard into the virtual cable and records it from the microphone side,
//! exactly as Discord would. The user's own microphone is muted throughout.
use std::sync::{atomic::Ordering::Relaxed, Arc};
use std::time::{Duration, Instant};
use vv_engine::{config::*, devices, encode::Format, sounds::SoundBuf, stream::Capture, tape::Sources, *};

fn main() {
    let secs: f32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(8.0);
    let lat = match std::env::args().nth(2).as_deref() { Some("low") => Latency::Low, Some("safe") => Latency::Safe, _ => Latency::Balanced };
    let dir = std::path::PathBuf::from(std::env::args().nth(3).unwrap_or(".".into()));
    let cfg = AudioConfig { muted: true, sound_monitor_volume: -60.0, sound_volume: 0.0, latency: lat, noise_reduction: 0.85, ..Default::default() };
    let e = Arc::new(Engine::start(cfg, Arc::new(|n| if let Notice::Error(m) = n { println!("NOTICE {m}") })));
    std::thread::sleep(Duration::from_millis(900));
    let st = e.shared.status.lock().unwrap().clone();
    println!("mic {:?} {} {}\ncable {:?} {} {} -> \"{}\"\nmonitor {:?} {} {}", st.mic.health, st.mic.name, st.mic.message, st.cable.health, st.cable.name, st.cable.message, st.mic_name, st.monitor.health, st.monitor.name, st.monitor.message);
    let Some(c) = st.devices.cable else { println!("no cable"); return };

    // Sweep-free test signal: 1 kHz tone with a click train for timing.
    let n = (secs * 48000.0) as usize;
    let sig: Vec<f32> = (0..n).map(|i| 0.25 * (i as f32 * 1000.0 / 48000.0 * std::f32::consts::TAU).sin()).collect();
    let mut cap = Capture::open(&c.capture_id, false, Some(128)).expect("open the cable's microphone");
    let mut rec: Vec<f32> = Vec::with_capacity(n + 96000);
    e.replay(Some((30, Sources { mic: false, voice: true, sounds: true, system: false })));
    e.record(dir.join("live_rec.wav"), Format::Wav, 0, Sources { mic: false, voice: false, sounds: true, system: false }, Box::new(|r| println!("record started: {r:?}")));
    let t0 = Instant::now();
    e.play_buffer(1, Arc::new(SoundBuf::from_mono(&sig)), 0.0, false, true);
    let mut first = None;
    while t0.elapsed().as_secs_f32() < secs + 0.4 {
        cap.wait(50);
        cap.read(|d, ch, k| {
            for i in 0..k { rec.push(d.map_or(0.0, |d| d[i * ch])); }
            if first.is_none() && d.is_some_and(|d| d.iter().any(|v| v.abs() > 0.01)) { first = Some(t0.elapsed()); }
        }).unwrap();
    }
    let m = &e.shared.meters;
    println!("sound reached the other program after {:?}", first);
    println!("engine: {:.2}% of one core, worst block {:.0}%, mic period {} frames, cable period {}, queue {} frames, underruns {}",
        m.load.get() * 100.0, m.load_max.take() * 100.0, m.mic_period.load(Relaxed), e.shared.out[0].period.load(Relaxed), e.shared.out[0].queued.load(Relaxed), e.shared.out[0].underruns.load(Relaxed));
    println!("delay inside: processing {:.1} ms + mic {:.1} ms + cable {:.1} ms", m.latency.load(Relaxed) as f32 / 48.0, m.mic_period.load(Relaxed) as f32 / 48.0, e.shared.out[0].queued.load(Relaxed) as f32 / 48.0);
    // Dropouts and clicks: take the tone away with a notch and look at what is left.
    let a = rec.iter().position(|v| v.abs() > 0.05).unwrap_or(0) + 4800;
    let b = (a + n).saturating_sub(14400).min(rec.len());
    if b > a {
        let w = std::f32::consts::TAU * 1000.0 / 48000.0;
        let (mut bad, mut worst, mut last) = (0, 0f32, 0);
        for i in a + 2..b {
            let r = (rec[i] - 2.0 * w.cos() * rec[i - 1] + rec[i - 2]).abs();
            worst = worst.max(r);
            if r > 0.004 && i > last + 480 { bad += 1; last = i; }
        }
        let rms = (rec[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt();
        println!("received {:.1} s, level {:.1} dB (sent {:.1}), clicks or gaps: {bad}, worst residue {worst:.5}", (b - a) as f32 / 48000.0, 20.0 * rms.log10(), 20.0 * (0.25f32 / 2f32.sqrt()).log10());
    } else { println!("NOTHING RECEIVED"); }
    for f in [Format::Wav, Format::Flac, Format::Mp3, Format::M4a] {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = Instant::now();
        e.save_replay(dir.join(format!("live_replay.{}", f.ext())), f, 256, 30, Box::new(move |r| { let _ = tx.send(r); }));
        let r = rx.recv_timeout(Duration::from_secs(10));
        println!("replay {}: {:?} in {:?}", f.ext(), r.map(|r| r.map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))), t.elapsed());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    e.stop_recording(Box::new(move |r| { let _ = tx.send(r); }));
    println!("recording: {:?}, frames {}", rx.recv_timeout(Duration::from_secs(5)), e.shared.tape.rec_frames.load(Relaxed));
    e.shutdown();
    let _ = devices::list();
    println!("closed cleanly");
}
