//! Is a sound read from the disk fast enough to play without a break? ahead <busy threads> <file>...
use std::sync::{atomic::{AtomicBool, Ordering::*}, Arc};
use std::time::{Duration, Instant};
use vv_engine::sounds;
fn main() {
    let mut a = std::env::args().skip(1);
    let busy: usize = a.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let stop = Arc::new(AtomicBool::new(false));
    let l: Vec<_> = (0..busy).map(|_| { let s = stop.clone(); std::thread::spawn(move || { let mut v = 1.0f64; while !s.load(Relaxed) { v = (v * 1.0001).sin() + 1.0; } std::hint::black_box(v); }) }).collect();
    for f in a {
        let t = Instant::now();
        let b = sounds::load(f.as_ref(), |e| println!("{e}"));
        let (mut first, mut late) = (None, 0);
        while !b.done.load(Acquire) && t.elapsed() < Duration::from_secs(12) {
            let r = b.ready.load(Acquire);
            if r > 0 && first.is_none() { first = Some(t.elapsed()); }
            if let Some(s) = first { if (t.elapsed() - s).as_secs_f32() * 48000.0 > r as f32 { late += 1; } }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("{:>7.1} MB  {:>6.1} s of sound: starts after {:?}, all read after {:?}, moments without sound {late}", std::fs::metadata(&f).map_or(0.0, |m| m.len() as f64 / 1e6), b.ready.load(Acquire) as f32 / 48000.0, first.unwrap_or(t.elapsed()), t.elapsed());
    }
    stop.store(true, Relaxed); l.into_iter().for_each(|t| { let _ = t.join(); });
}
