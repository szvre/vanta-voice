//! How well does the sound hold up on a busy PC? stress <seconds> <low|balanced|safe> <busy threads>
//! Plays nothing and keeps the microphone muted; only late deliveries are counted.
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc};
use std::time::Duration;
use vv_engine::{config::*, *};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let secs: f32 = a.first().and_then(|s| s.parse().ok()).unwrap_or(6.0);
    let latency = match a.get(1).map(|s| s.as_str()) { Some("low") => Latency::Low, Some("safe") => Latency::Safe, _ => Latency::Balanced };
    let busy: usize = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cfg = AudioConfig { muted: true, sounds_to_mic: false, sound_monitor_volume: -60.0, latency, ..Default::default() };
    let e = Engine::start(cfg, Arc::new(|n| if let Notice::Error(m) = n { println!("NOTICE {m}") }));
    std::thread::sleep(Duration::from_millis(1200));
    let stop = Arc::new(AtomicBool::new(false));
    let load: Vec<_> = (0..busy).map(|_| { let s = stop.clone(); std::thread::spawn(move || { let mut v = 1.0f64; while !s.load(Relaxed) { for _ in 0..1000 { v = (v * 1.0001).sin() + 1.0; } } std::hint::black_box(v); }) }).collect();
    let (m, o) = (&e.shared.meters, &e.shared.out);
    m.load_max.take();
    let before = [o[0].underruns.load(Relaxed), o[1].underruns.load(Relaxed), m.blocks.load(Relaxed) as u32];
    std::thread::sleep(Duration::from_secs_f32(secs));
    println!("{latency:?}, {busy} busy threads: mic period {} cable {} speakers {} | waiting {} and {} frames | gaps: cable {} speakers {} | blocks {} | load {:.2}% worst {:.0}%",
        m.mic_period.load(Relaxed), o[0].period.load(Relaxed), o[1].period.load(Relaxed), o[0].queued.load(Relaxed), o[1].queued.load(Relaxed),
        o[0].underruns.load(Relaxed) - before[0], o[1].underruns.load(Relaxed) - before[1], m.blocks.load(Relaxed) as u32 - before[2], m.load.get() * 100.0, m.load_max.take() * 100.0);
    stop.store(true, Relaxed);
    load.into_iter().for_each(|t| { let _ = t.join(); });
    e.shutdown();
}
