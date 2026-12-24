// The finished interface, compiled into the program (see tools/bundle.mjs).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bundle.rs"));

type Answer = wry::http::Response<std::borrow::Cow<'static, [u8]>>;

fn asset(path: &str) -> Answer {
    let p = path.trim_start_matches('/');
    let hit = FILES.iter().find(|f| f.0 == p);
    let kind = match p.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let b = wry::http::Response::builder()
        .status(if hit.is_some() { 200 } else { 404 })
        .header("Content-Type", kind)
        .header("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'");
    b.body(std::borrow::Cow::Borrowed(hit.map_or(&b""[..], |f| f.1))).unwrap_or_default()
}
