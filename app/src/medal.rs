//! Finds the clips that Medal saved on this PC. Nothing is sent anywhere and
//! Medal's own files are only read.
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

#[derive(Serialize)]
pub struct Clip {
    pub path: PathBuf,
    /// The title given in Medal, or empty
    pub name: String,
    pub game: String,
    /// Seconds since 1970
    pub when: u64,
    pub seconds: f32,
    /// Address of its picture, or empty
    pub image: String,
}

/// Pictures the window may ask for, by number. Nothing else can be read through it.
static IMAGES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn image(n: &str) -> Option<Vec<u8>> {
    let p = IMAGES.lock().ok()?.get(n.parse::<usize>().ok()?)?.clone();
    std::fs::read(p).ok()
}

fn json(p: PathBuf) -> Value {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase().replace('/', "\\")
}

fn walk(d: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, n) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 && !n.starts_with('.') && !["temp", "video-editor", "databases"].contains(&n.as_str()) {
                walk(&p, depth - 1, out);
            }
        } else if n.ends_with(".mp4") && out.len() < 5000 {
            out.push(p);
        }
    }
}

/// Medal names a clip after the game and the time until the user does.
fn title(raw: &str, game: &str) -> String {
    let t = raw.trim();
    let dated = t.chars().filter(|c| *c == '/' || *c == ':' || *c == '-').count() >= 3 && t.chars().filter(char::is_ascii_digit).count() >= 10;
    if dated || t.starts_with("MedalTV") || t.eq_ignore_ascii_case(game) || t.eq_ignore_ascii_case("untitled") { String::new() } else { t.chars().take(120).collect() }
}

/// What Medal knows about a clip
#[derive(Default)]
struct Info {
    path: PathBuf,
    title: String,
    when: Option<u64>,
    seconds: f32,
    image: Option<PathBuf>,
}

/// Medal's list: a database in newer versions, clips.json in older ones.
fn known(medal: &Path) -> Vec<Info> {
    let mut out: Vec<Info> = json(medal.join("store").join("clips.json")).as_object().into_iter().flatten().filter_map(|(_, c)| {
        Some(Info {
            path: c["FilePath"].as_str()?.into(),
            title: c["GameTitle"].as_str().unwrap_or("").into(),
            when: c["TimeCreated"].as_f64().map(|t| t as u64),
            seconds: c["metadata"]["clipDurationSec"].as_f64().unwrap_or(0.0) as f32,
            image: c["Image"].as_str().map(PathBuf::from),
        })
    }).collect();
    for e in std::fs::read_dir(medal).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if !(n.starts_with("medal-") && n.ends_with(".db")) {
            continue;
        }
        // Read a copy, so Medal's own file is never opened or locked.
        let copy = std::env::temp_dir().join(format!("vanta-voice-{}-{n}", std::process::id()));
        let beside = |p: &Path, s: &str| PathBuf::from(format!("{}{s}", p.display()));
        if std::fs::copy(e.path(), &copy).is_ok() {
            let _ = std::fs::copy(beside(&e.path(), "-wal"), beside(&copy, "-wal"));
            let sql = "SELECT video_path, CAST(created_at AS TEXT), thumbnail_path, metadata FROM contents WHERE video_path IS NOT NULL";
            for r in crate::sqlite::rows(&copy, sql, 4) {
                let text = |i: usize| String::from_utf8_lossy(&r[i]).to_string();
                out.push(Info {
                    path: text(0).into(),
                    title: crate::sqlite::field(&r[3], "title").unwrap_or_default(),
                    when: text(1).parse().ok(),
                    seconds: crate::sqlite::field(&r[3], "clipDuration").and_then(|s| s.parse().ok()).unwrap_or(0.0),
                    image: (!r[2].is_empty()).then(|| text(2).into()),
                });
            }
        }
        for s in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(beside(&copy, s));
        }
    }
    out
}

pub fn list(chosen: &str) -> Vec<Clip> {
    find(chosen, &PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Medal"))
}

fn find(chosen: &str, medal: &Path) -> Vec<Clip> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if chosen.is_empty() {
        if let Some(f) = find_text(&json(medal.join("store").join("settings.json")), "clipFolder") {
            roots.push(f.into());
        }
    } else {
        roots.push(chosen.into());
    }
    // Later entries win, so the database goes before the older list.
    let known: HashMap<String, Info> = known(medal).into_iter().map(|i| (key(&i.path), i)).collect();
    let mut files = Vec::new();
    roots.iter().for_each(|r| walk(r, 3, &mut files));
    if chosen.is_empty() {
        files.extend(known.values().map(|i| i.path.clone()).filter(|p| p.is_file()));
    }
    let none = Info::default();
    let (mut seen, mut images, mut out) = (HashSet::new(), Vec::new(), Vec::new());
    for path in files {
        let k = key(&path);
        if !seen.insert(k.clone()) {
            continue;
        }
        let Ok(m) = path.metadata() else { continue };
        let c = known.get(&k).unwrap_or(&none);
        let folder = path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().split_whitespace().collect::<Vec<_>>().join(" ");
        let game = if ["clips", "edits", "reels", "medal"].contains(&folder.to_lowercase().as_str()) { String::new() } else { folder };
        let when = c.when.or_else(|| m.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())).unwrap_or(0);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let pic = c.image.iter().cloned().chain(roots.iter().map(|r| r.join("Thumbnails").join(format!("{stem}.jpg")))).find(|p| {
            p.extension().is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|x| e.eq_ignore_ascii_case(x))) && p.is_file()
        });
        let image = if let Some(pic) = pic {
            images.push(pic);
            format!("/medal/{}", images.len() - 1)
        } else {
            String::new()
        };
        let name = title(&c.title, &game);
        out.push(Clip { name, game, when, seconds: c.seconds, image, path });
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.when));
    if let Ok(mut i) = IMAGES.lock() {
        *i = images;
    }
    out
}

/// The first text with this name, however deep it sits.
fn find_text(v: &Value, name: &str) -> Option<String> {
    match v {
        Value::Object(o) => o.get(name).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from).or_else(|| o.values().find_map(|x| find_text(x, name))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts only, on the Medal of this PC: cargo test -- --ignored --nocapture this_pc
    #[test]
    #[ignore]
    fn this_pc() {
        let t = std::time::Instant::now();
        let l = list("");
        println!("{} clips in {:?}: {} with a picture, {} with a length, {} with a title", l.len(), t.elapsed(), l.iter().filter(|c| !c.image.is_empty()).count(), l.iter().filter(|c| c.seconds > 0.0).count(), l.iter().filter(|c| !c.name.is_empty()).count());
    }

    #[test]
    fn clips_are_found_with_their_titles() {
        let d = std::env::temp_dir().join(format!("vv-medal-{}", std::process::id()));
        let (store, clips) = (d.join("store"), d.join("Medal").join("Clips").join("Feather  Minecraft"));
        std::fs::create_dir_all(&store).unwrap();
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::create_dir_all(d.join("Medal").join("Temp")).unwrap();
        for f in ["a.mp4", "b.mp4", "a.jpg", "notes.txt"] {
            std::fs::write(clips.join(f), b"x").unwrap();
        }
        std::fs::write(d.join("Medal").join("Temp").join("half.mp4"), b"x").unwrap();
        std::fs::write(store.join("settings.json"), serde_json::json!({"recorder": {"clipFolder": d.join("Medal")}}).to_string()).unwrap();
        std::fs::write(store.join("clips.json"), serde_json::json!({
            "1": {"FilePath": clips.join("a.mp4"), "Image": clips.join("a.jpg"), "GameTitle": "He fell off", "TimeCreated": 4e9, "metadata": {"clipDurationSec": 30}},
            "2": {"FilePath": clips.join("gone.mp4"), "GameTitle": "Deleted"},
            "3": {"FilePath": clips.join("b.mp4"), "GameTitle": "Minecraft 16/02/2026 02:13:21", "TimeCreated": 1.0},
        }).to_string()).unwrap();
        let l = find("", &d);
        assert_eq!(l.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["He fell off", ""]);
        assert_eq!((l[0].game.as_str(), l[0].seconds), ("Feather Minecraft", 30.0));
        assert!(image(l[0].image.rsplit('/').next().unwrap()).is_some() && l[1].image.is_empty());
        assert!(image("7").is_none() && image("../a").is_none());
        // A picture beside Medal's own folders is found by name
        std::fs::create_dir_all(d.join("Medal").join("Thumbnails")).unwrap();
        std::fs::write(d.join("Medal").join("Thumbnails").join("b.jpg"), b"x").unwrap();
        assert!(!find("", &d)[1].image.is_empty());
        // Without Medal there is simply nothing
        assert!(find("", &d.join("none")).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }
}
