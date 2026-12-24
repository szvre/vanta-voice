//! pack <wav dir> <out dir>: turns the starter sounds into small MP3 files.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::create_dir_all(&a[2]).unwrap();
    for f in std::fs::read_dir(&a[1]).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")) {
        let to = std::path::Path::new(&a[2]).join(f.with_extension("mp3").file_name().unwrap());
        let _ = std::fs::remove_file(&to);
        vv_engine::sounds::convert(&f, &to, vv_engine::encode::Format::Mp3, 128).unwrap();
        let (x, y) = (vv_engine::sounds::probe(&f).unwrap(), vv_engine::sounds::probe(&to).unwrap());
        println!("{:<20} {:.2}s -> {:.2}s, {} KB, level {:+.1} dB", f.file_stem().unwrap().to_string_lossy(), x.seconds, y.seconds, std::fs::metadata(&to).unwrap().len() / 1024, y.gain_db);
    }
}
