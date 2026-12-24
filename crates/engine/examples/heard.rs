//! What instant replay hears on this PC: another program plays 16 kHz while this
//! one plays 14 kHz to the headphones, both so quiet that nobody notices. The
//! replay has to hold the first tone and not the second. heard.exe [seconds]
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use vv_engine::{config::*, sounds::SoundBuf, tape::Sources, *};

fn level(d: &[[f32; 2]], hz: f64) -> f64 {
    let (mut a, mut b, mut w2) = (0.0, 0.0, 0.0);
    for (i, f) in d.iter().enumerate() {
        let w = 0.5 - 0.5 * (i as f64 / d.len() as f64 * std::f64::consts::TAU).cos();
        let p = i as f64 * hz / 48000.0 * std::f64::consts::TAU;
        a += f[0] as f64 * w * p.cos();
        b += f[0] as f64 * w * p.sin();
        w2 += w;
    }
    20.0 * ((a * a + b * b).sqrt() * 2.0 / w2).max(1e-9).log10()
}

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    let cfg = AudioConfig { muted: true, sounds_to_mic: false, sound_volume: -60.0, sound_monitor_volume: 0.0, ..Default::default() };
    let e = Arc::new(Engine::start(cfg, Arc::new(|n| match n { Notice::Error(m) => println!("NOTICE {m}"), Notice::Source => println!("the program has closed"), _ => {} })));
    e.replay(Some((30, Sources { mic: false, voice: false, sounds: false, system: true })));
    std::thread::sleep(Duration::from_millis(1200));
    // heard.exe follow <pid>: listen to one program until it closes, then to all again
    if let Some(pid) = std::env::args().nth(2).and_then(|p| p.parse().ok()) {
        e.system_source(pid);
        std::thread::sleep(Duration::from_secs(1));
        println!("listening to {}", e.shared.source.load(std::sync::atomic::Ordering::Relaxed));
        std::thread::sleep(Duration::from_secs(secs));
        println!("listening to {}, 0 is everything", e.shared.source.load(std::sync::atomic::Ordering::Relaxed));
        e.shutdown();
        return;
    }
    let own: Vec<f32> = (0..secs as usize * 48000).map(|i| 0.0018 * (i as f64 * 14000.0 / 48000.0 * std::f64::consts::TAU).sin() as f32).collect();
    e.play_buffer(1, Arc::new(SoundBuf::from_mono(&own)), 0.0, false, false);
    std::thread::sleep(Duration::from_secs(secs));
    let (tx, rx) = mpsc::channel();
    let t = Instant::now();
    e.snapshot_replay(Box::new(move |r| { let _ = tx.send(r); }));
    let d = rx.recv_timeout(Duration::from_secs(5)).expect("an answer");
    println!("{:.1} s held, answered in {:?}", d.len() as f32 / 48000.0, t.elapsed());
    // Short pieces: a tone from another clock drifts too much for one long look.
    let mid = |hz: f64| { let mut l: Vec<f64> = d.chunks_exact(4800).map(|c| level(c, hz)).collect(); l.sort_by(f64::total_cmp); (l[l.len() / 2], l[l.len() - 1]) };
    println!("middle and loudest piece: other {:.1?}, own {:.1?}, nothing {:.1?}", mid(16000.0), mid(14000.0), mid(15000.0));
    // Level and pitch second by second, wherever the tone really is.
    let find = |c: &[[f32; 2]]| (-120..=120).map(|o| (level(c, 16000.0 + o as f64 * 0.5), o as f64 * 0.5)).fold((-999.0, 0.0), |a: (f64, f64), b| if b.0 > a.0 { b } else { a });
    println!("each second, dB (Hz off): {}", d.chunks_exact(48000).map(|c| find(&c[24000..33600])).map(|(l, o)| format!("{l:.0} ({o:+})")).collect::<Vec<_>>().join("  "));
    println!("other program 16 kHz: {:.1} dB, own headphones 14 kHz: {:.1} dB, nothing at 15 kHz: {:.1} dB", level(&d, 16000.0), level(&d, 14000.0), level(&d, 15000.0));
    println!("empty stretches over 5 ms: {}", d.chunks(240).filter(|c| c.iter().all(|f| f[0] == 0.0 && f[1] == 0.0)).count());
    e.shutdown();
}
