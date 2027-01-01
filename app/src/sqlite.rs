//! Reads rows from a SQLite file with the reader that is part of Windows.
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;

#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(file: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_column_blob(st: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(st: *mut c_void, i: c_int) -> c_int;
}

/// The columns of every row as bytes. Anything that goes wrong gives no rows.
pub fn rows(file: &Path, sql: &str, columns: usize) -> Vec<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let (Ok(f), Ok(q)) = (CString::new(file.to_string_lossy().as_bytes()), CString::new(sql)) else { return out };
    // SAFETY: the handles are only used between a successful open and their close,
    // and a column is copied before the next step.
    unsafe {
        let (mut db, mut st) = (std::ptr::null_mut(), std::ptr::null_mut());
        // 2: read and write, which a copy with a journal beside it needs
        if sqlite3_open_v2(f.as_ptr(), &mut db, 2, std::ptr::null()) == 0 && sqlite3_prepare_v2(db, q.as_ptr(), -1, &mut st, std::ptr::null_mut()) == 0 {
            while sqlite3_step(st) == 100 && out.len() < 20_000 {
                out.push((0..columns as c_int).map(|i| {
                    let (p, n) = (sqlite3_column_blob(st, i), sqlite3_column_bytes(st, i));
                    if p.is_null() || n <= 0 { Vec::new() } else { std::slice::from_raw_parts(p, n as usize).to_vec() }
                }).collect());
            }
        }
        sqlite3_finalize(st);
        sqlite3_close(db);
    }
    out
}

/// One value of SQLite's compact JSON: its type, its bytes, and what follows.
fn value(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (kind, size) = (b.first()? & 15, b[0] >> 4);
    let extra = match size { 12 => 1, 13 => 2, 14 => 4, 15 => 8, _ => 0 };
    let n = if extra == 0 { size as usize } else { b.get(1..1 + extra)?.iter().fold(0usize, |n, x| (n << 8) | *x as usize) };
    let (from, to) = (1 + extra, (1 + extra).checked_add(n)?);
    Some((kind, b.get(from..to)?, &b[to..]))
}

/// A text or number directly inside an object, in compact or in written JSON.
pub fn field(b: &[u8], name: &str) -> Option<String> {
    if b.first() == Some(&b'{') {
        let v: serde_json::Value = serde_json::from_slice(b).ok()?;
        return v[name].as_str().map(String::from).or_else(|| v[name].as_f64().map(|n| n.to_string()));
    }
    let (12, mut at, _) = value(b)? else { return None };
    while !at.is_empty() {
        let (_, key, rest) = value(at)?;
        let (kind, v, rest) = value(rest)?;
        if key == name.as_bytes() {
            let s = std::str::from_utf8(v).ok()?;
            return match kind {
                // Text with JSON escapes in it
                8 => serde_json::from_str(&format!("\"{s}\"")).ok(),
                3..=7 | 9 | 10 => Some(s.to_string()),
                _ => None,
            };
        }
        at = rest;
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn compact_json_is_read() {
        // {"title":"Hi","n":{"title":"no"},"clipDuration":30.5,"e":"a\"b"}
        let mut b = vec![0xcc, 0];
        b.extend(b"\x57title\x27Hi\x17n\x9c\x57title\x27no\xc7\x0cclipDuration\x4530.5\x17e\x48a\\\"b");
        b[1] = (b.len() - 2) as u8;
        assert_eq!(super::field(&b, "title").as_deref(), Some("Hi"));
        assert_eq!(super::field(&b, "clipDuration").as_deref(), Some("30.5"));
        assert_eq!(super::field(&b, "e").as_deref(), Some("a\"b"));
        assert_eq!(super::field(&b, "missing"), None);
        assert_eq!(super::field(br#"{"title":"Hi"}"#, "title").as_deref(), Some("Hi"));
        // Broken data never panics
        for n in 0..b.len() {
            let _ = super::field(&b[..n], "zzz");
        }
    }
}
