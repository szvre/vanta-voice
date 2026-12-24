//! Saves known sounds in every format and measures them again, second by second.
//! Nothing is played. files.exe <folder>
use vv_engine::{encode::{Encoder, Format}, sounds, tape::louder};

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
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    // 14 s of silence first, like a replay in which the sound starts late
    for (name, hz, db) in [("quiet high tone", 16000.0f64, -55.0f64), ("normal high tone", 16000.0, -26.0), ("normal middle tone", 1000.0, -20.0), ("quiet middle tone", 1000.0, -45.0)] {
        let amp = 10f64.powf(db / 20.0);
        let src: Vec<[f32; 2]> = (0..48000 * 28).map(|i| [if i < 48000 * 14 { 0.0 } else { (amp * (i as f64 * hz / 48000.0 * std::f64::consts::TAU).sin()) as f32 }; 2]).collect();
        for f in [Format::Mp3, Format::M4a, Format::Flac] {
            let mut d = src.clone();
            louder(&mut d);
            let p = dir.join(format!("t.{}", f.ext()));
            let mut e = Encoder::create(&p, f, 320).expect("a file");
            d.chunks(4800).for_each(|c| e.write(c).expect("written"));
            e.finish().expect("finished");
            let w = dir.join("back.wav");
            let _ = std::fs::remove_file(&w);
            sounds::convert(&p, &w, Format::Wav, 0).expect("readable");
            let b = std::fs::read(&w).expect("a WAV file");
            let back: Vec<[f32; 2]> = b[44..].chunks_exact(6).map(|c| [i32::from_le_bytes([0, c[0], c[1], c[2]]) as f32 / 2147483648.0; 2]).collect();
            let _ = std::fs::remove_file(w);
            let l: Vec<String> = back[48000 * 14..].chunks_exact(48000).map(|c| format!("{:.1}", level(c, hz))).collect();
            println!("{name}, {}: before {:.1}, after {}", f.ext(), level(&d[48000 * 20..48000 * 21], hz), l.join(" "));
            let _ = std::fs::remove_file(p);
        }
    }
}
