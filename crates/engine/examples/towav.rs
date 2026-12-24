//! towav <in> <out.wav>: any audio or video file Windows can play to a WAV file.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let _ = std::fs::remove_file(&a[2]);
    vv_engine::sounds::convert(a[1].as_ref(), a[2].as_ref(), vv_engine::encode::Format::Wav, 0).unwrap();
}
