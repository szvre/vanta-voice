//! Commands from the interface and from shortcuts.
use crate::starter::STARTER;
use crate::overlay::Icon;
use crate::store::*;
use crate::{driver, update, win, App, Ev};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use vv_engine::encode::Format;
use vv_engine::sounds::{self, SoundBuf};

/// Keys of players that are not soundboard sounds
const PREVIEW: u64 = 1;
const REPLAY: u64 = 2;
const TAKE: u64 = 3;

/// The recording that is being listened to. Long ones are read in parts, so
/// that hours of sound never have to fit into memory.
#[derive(Default)]
pub struct Listen {
    path: PathBuf,
    seconds: f32,
    /// Where the part in memory starts
    base: f32,
    /// Last position seen inside that part
    last: f32,
    mic: bool,
    buf: Option<Arc<SoundBuf>>,
}

type R = Result<Value, String>;

pub struct Taking {
    pub path: PathBuf,
    pub name: String,
    /// Goes to the soundboard instead of the recordings
    pub clip: bool,
    /// The recorder has answered that it runs
    pub started: bool,
}

/// "30 seconds", "2 minutes"
pub fn length(s: u32) -> String {
    match s {
        0 | 1 => "second".into(),
        2..=59 => format!("{s} seconds"),
        60 => "minute".into(),
        _ if s % 60 == 0 => format!("{} minutes", s / 60),
        _ => format!("{}:{:02} minutes", s / 60, s % 60),
    }
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}
fn on(v: &Value, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("Unexpected value: {e}"))
}
/// Lay the given fields over an existing value.
fn patch<T: serde::Serialize + serde::de::DeserializeOwned>(cur: &T, p: &Value) -> Result<T, String> {
    let mut v = serde_json::to_value(cur).map_err(|e| e.to_string())?;
    if let (Some(a), Some(b)) = (v.as_object_mut(), p.as_object()) {
        b.iter().for_each(|(k, x)| {
            a.insert(k.clone(), x.clone());
        });
    }
    parse(&v)
}

fn stamp(pattern: &str, kind: &str) -> String {
    let t = win::local_time();
    let n = pattern
        .replace("{type}", kind)
        .replace("{voice}", "")
        .replace("{date}", &format!("{:04}-{:02}-{:02}", t[0], t[1], t[2]))
        .replace("{time}", &format!("{:02}.{:02}.{:02}", t[3], t[4], t[5]));
    safe_name(&n)
}

impl App {
    /// Run something slow elsewhere and come back with the result.
    fn work<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        let p = self.proxy.clone();
        let _ = std::thread::Builder::new().name("vv-work".into()).spawn(move || {
            let r = f();
            let _ = p.send_event(Ev::Do(Box::new(move |a| then(a, r))));
        });
    }

    fn reply(&self, id: &Value, r: R) {
        if !id.is_null() {
            self.emit("reply", match r {
                Ok(v) => json!({"id": id, "ok": v}),
                Err(e) => json!({"id": id, "error": e}),
            });
        }
    }

    pub fn ipc(&mut self, s: &str) {
        let Ok(m) = serde_json::from_str::<Value>(s) else { return };
        let id = m["id"].clone();
        match self.command(m["cmd"].as_str().unwrap_or_default(), &m["args"], &id) {
            Some(r) => self.reply(&id, r),
            None => {} // answered later
        }
    }

    fn command(&mut self, cmd: &str, a: &Value, id: &Value) -> Option<R> {
        let ok = Some(Ok(Value::Null));
        macro_rules! tri {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(e) => return Some(Err(e.to_string())),
                }
            };
        }
        match cmd {
            "init" => {
                let notes = std::mem::take(&mut self.store.notes);
                let st = self.engine.shared.status.lock().map(|s| s.clone()).unwrap_or_default();
                return Some(Ok(json!({
                    "settings": self.store.settings, "status": st, "boards": self.store.boards,
                    "takes": self.store.takes, "version": crate::VERSION, "autostart": win::autostart(), "folder": self.store.record_folder(),
                    "updates": update::FEED.is_some(), "notes": notes, "driverPage": driver::PAGE,
                })));
            }
            "meters" => return Some(Ok(self.meters())),

            "audio.set" => {
                self.store.settings.audio = tri!(patch(&self.store.settings.audio, a)).sanitized();
                self.audio_changed(false);
            }
            "devices.refresh" => self.engine.refresh(),
            "programs" => {
                let id = id.clone();
                self.work(vv_engine::sound_programs, move |app, l| {
                    let list: Vec<Value> = l.into_iter().map(|(p, n)| json!({"pid": p, "name": n})).collect();
                    app.reply(&id, Ok(json!({"list": list, "pid": app.engine.shared.source.load(Relaxed)})));
                });
                return None;
            }
            "system.source" => self.engine.system_source(a["pid"].as_u64().unwrap_or(0) as u32),

            "app.set" => {
                self.store.settings.app = tri!(patch(&self.store.settings.app, a));
                self.store.settings.app.zoom = self.store.settings.app.zoom.clamp(0.7, 1.6);
                self.store.dirty.settings = true;
                self.restyle();
            }
            "ui.set" => {
                self.store.settings.ui = a.clone();
                self.store.dirty.settings = true;
            }
            "autostart" => tri!(win::set_autostart(on(a, "on"))),
            "gaming" => self.hide_soon(),
            "popup.test" => self.overlay_example(),
            "quit" => self.quit = true,
            "open.url" => {
                let u = text(a, "url");
                if u.starts_with("https://") || u.starts_with("ms-settings:") {
                    win::open(&u);
                }
            }

            "voice.save" => {
                let name: String = text(a, "name").trim().chars().take(40).collect();
                if name.is_empty() {
                    return Some(Err("Give the voice a name first.".into()));
                }
                let (id, params) = (a["id"].as_u64(), self.store.settings.audio.voice);
                match self.store.settings.saved.iter_mut().find(|v| Some(v.id) == id) {
                    Some(v) => (v.name, v.params) = (name, params),
                    None => self.store.settings.saved.push(Saved { id: new_id(), name, params }),
                }
                self.saved_changed();
            }
            "voice.use" => self.use_voice(a["id"].as_u64().unwrap_or(0)),
            "voice.delete" => {
                let i = a["id"].as_u64().unwrap_or(0);
                self.store.settings.saved.retain(|v| v.id != i);
                if self.store.settings.hotkeys.remove(&format!("voice:{i}")).is_some() {
                    self.hotkeys().set(&self.store.settings.hotkeys);
                    self.emit("hotkeys", json!(self.store.settings.hotkeys));
                }
                self.saved_changed();
            }
            "preview.stop" => {
                self.engine.stop(PREVIEW);
                self.engine.stop(REPLAY);
            }
            "sound.add" => {
                let cat = a["category"].as_str().map(String::from);
                self.work(
                    || {
                        rfd::FileDialog::new().set_title("Add sounds")
                            .add_filter("Audio files", &["mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "mp4", "aiff", "aif", "mkv", "webm"])
                            .add_filter("All files", &["*"]).pick_files()
                    },
                    move |app, f| app.add_sounds(f.unwrap_or_default(), cat),
                );
            }
            #[cfg(feature = "uitest")]
            "test.drop" => self.add_sounds(tri!(parse(&a["paths"])), None),
            "sound.set" => {
                let i = a["id"].as_u64().unwrap_or(0);
                let Some(s) = self.store.boards.find(i) else { return Some(Err("That sound no longer exists.".into())) };
                let mut n: Sound = tri!(patch(s, &a["set"]));
                // These describe the file and are not the interface's to change.
                n.id = s.id;
                n.file = s.file.clone();
                n.level = s.level;
                n.volume = if n.volume.is_finite() { n.volume.clamp(-60.0, 12.0) } else { 0.0 };
                n.name = n.name.chars().take(80).collect();
                *s = n;
                let (g, l) = (s.volume + s.level, s.looped);
                self.store.dirty.boards = true;
                self.engine.sound_gain(i, g);
                self.engine.sound_loop(i, l);
                if !on(a, "quiet") {
                    self.emit("boards", json!(self.store.boards));
                }
            }
            "sound.remove" => {
                let i = a["id"].as_u64().unwrap_or(0);
                self.engine.stop(i);
                let mut gone = None;
                for b in &mut self.store.boards.boards {
                    if let Some(k) = b.sounds.iter().position(|s| s.id == i) {
                        gone = Some(b.sounds.remove(k).file);
                    }
                }
                if let Some(f) = gone {
                    // Our own copy, never the user's original file.
                    let p = self.store.sound_path(&f);
                    self.engine.forget(&p);
                    if !self.store.boards.boards.iter().flat_map(|b| &b.sounds).any(|s| s.file == f) {
                        let _ = std::fs::remove_file(p);
                    }
                }
                self.store.settings.hotkeys.remove(&format!("sound:{i}"));
                self.store.dirty.boards = true;
                self.store.dirty.settings = true;
                self.hotkeys().set(&self.store.settings.hotkeys);
                self.emit("boards", json!(self.store.boards));
                self.emit("hotkeys", json!(self.store.settings.hotkeys));
            }
            "medal.list" | "medal.folder" => {
                let (id, cur, ask) = (id.clone(), self.store.settings.app.medal_folder.clone(), cmd == "medal.folder");
                self.work(
                    move || {
                        let new = ask.then(|| rfd::FileDialog::new().set_title("Where are your Medal clips?").pick_folder()).flatten();
                        let f = new.map_or(cur, |p| p.to_string_lossy().to_string());
                        (crate::medal::list(&f), f)
                    },
                    move |app, (l, f)| {
                        if app.store.settings.app.medal_folder != f {
                            app.store.settings.app.medal_folder = f;
                            app.store.dirty.settings = true;
                        }
                        app.reply(&id, Ok(json!(l)));
                    },
                );
                return None;
            }
            // A video or sound that is not on the soundboard yet
            "clip.open" => {
                let (id, p) = (id.clone(), PathBuf::from(text(a, "path")));
                self.work(move || sounds::probe_any(&p), move |app, r| app.reply(&id, r.map(|p| json!({"seconds": p.seconds, "peaks": p.peaks}))));
                return None;
            }
            "clip.play" => self.play_take(text(a, "path").into(), a["seconds"].as_f64().unwrap_or(0.0) as f32, a["at"].as_f64().unwrap_or(0.0) as f32, false),
            "clip.add" => return self.sound_from_clip(a, id),
            "sound.play" => self.play_sound(a["id"].as_u64().unwrap_or(0), on(a, "private")),
            "sound.starter" => self.add_starter(),
            "sound.record" => self.toggle_clip(),
            "sound.stop" => self.engine.stop(a["id"].as_u64().unwrap_or(0)),
            "sound.stopAll" => self.engine.stop_all(),
            "sound.pause" => self.engine.pause(a["id"].as_u64().unwrap_or(0), on(a, "on")),
            "sound.pauseAll" => self.engine.pause_all(on(a, "on")),

            "board.select" | "board.create" | "board.rename" | "board.delete" | "category.create" | "category.rename" | "category.delete" => {
                let (i, n) = (a["id"].as_u64().unwrap_or(0), text(a, "name").trim().chars().take(40).collect::<String>());
                let b = &mut self.store.boards;
                if n.is_empty() && !matches!(cmd, "board.select" | "board.delete") {
                    return Some(Err("Type a name first.".into()));
                }
                match cmd {
                    "board.select" => b.active = i,
                    "board.create" => {
                        let id = new_id();
                        b.boards.push(Board { id, name: n, ..Default::default() });
                        b.active = id;
                    }
                    "board.rename" => b.boards.iter_mut().filter(|x| x.id == i).for_each(|x| x.name = n.clone()),
                    "board.delete" => {
                        if b.boards.len() < 2 {
                            return Some(Err("The last soundboard can't be deleted.".into()));
                        }
                        if b.boards.iter().any(|x| x.id == i && !x.sounds.is_empty()) {
                            return Some(Err("Remove the sounds in it first.".into()));
                        }
                        b.boards.retain(|x| x.id != i);
                    }
                    "category.create" => {
                        let c = &mut b.active().categories;
                        if !c.contains(&n) {
                            c.push(n);
                        }
                    }
                    "category.rename" => {
                        let (old, b) = (text(a, "old"), b.active());
                        if old != n {
                            // Taking the name of another group joins the two.
                            b.categories.retain(|c| *c != n);
                        }
                        b.categories.iter_mut().filter(|c| **c == old).for_each(|c| *c = n.clone());
                        b.sounds.iter_mut().filter(|s| s.category == old).for_each(|s| s.category = n.clone());
                    }
                    _ => {
                        let b = b.active();
                        b.categories.retain(|c| *c != n);
                        b.sounds.iter_mut().filter(|s| s.category == n).for_each(|s| s.category.clear());
                    }
                }
                self.store.boards.active();
                self.store.dirty.boards = true;
                self.emit("boards", json!(self.store.boards));
            }

            "hotkey.capture" => self.hotkeys().capture(on(a, "on")),
            // Actions whose keys other programs react to as well
            "hotkey.taken" => return Some(Ok(json!(self.store.settings.hotkeys.iter().filter(|(_, c)| crate::hotkeys::taken(c)).map(|(a, _)| a).collect::<Vec<_>>()))),
            "hotkey.set" => {
                let act = text(a, "action");
                let c: Option<Combo> = tri!(parse(&a["combo"]));
                let h = &mut self.store.settings.hotkeys;
                match c {
                    Some(c) => {
                        // One combination does one thing.
                        h.retain(|_, x| *x != c);
                        h.insert(act, c);
                    }
                    None => {
                        h.remove(&act);
                    }
                }
                self.store.dirty.settings = true;
                self.hotkeys().set(&self.store.settings.hotkeys);
                self.emit("hotkeys", json!(self.store.settings.hotkeys));
            }

            "replay.set" => {
                self.store.settings.replay = tri!(patch(&self.store.settings.replay, a));
                self.store.settings.replay.seconds = self.store.settings.replay.seconds.clamp(5, 600);
                self.store.dirty.settings = true;
                self.apply_replay();
                self.sync_tray();
            }
            "replay.save" => self.save_replay(false),
            "replay.toBoard" => self.save_replay(true),
            "replay.play" => {
                let (p, id) = (self.proxy.clone(), id.clone());
                self.engine.snapshot_replay(Box::new(move |x| {
                    let mut x = x;
                    vv_engine::tape::louder(&mut x);
                    let sec = x.len() as f32 / 48_000.0;
                    let b = Arc::new(SoundBuf::from_frames(x.into_iter()));
                    let _ = p.send_event(Ev::Do(Box::new(move |app| {
                        if sec < 0.2 {
                            return app.reply(&id, Err("Instant replay only just started. Try again in a moment.".into()));
                        }
                        app.engine.stop(REPLAY);
                        app.engine.play_buffer(REPLAY, b, 0.0, false, false);
                        app.reply(&id, Ok(json!(sec)));
                    })));
                }));
                return None;
            }

            "record.set" => {
                self.store.settings.recording = tri!(patch(&self.store.settings.recording, a));
                self.store.dirty.settings = true;
                return Some(Ok(json!(self.store.record_folder())));
            }
            "record.folder" => {
                let (id, cur) = (id.clone(), self.store.record_folder());
                self.work(move || rfd::FileDialog::new().set_title("Save recordings in").set_directory(cur).pick_folder(), move |app, f| {
                    if let Some(f) = f {
                        app.store.settings.recording.folder = f.to_string_lossy().into();
                        app.store.dirty.settings = true;
                    }
                    app.reply(&id, Ok(json!(app.store.record_folder())));
                });
                return None;
            }
            "record.start" => self.start_recording(false),
            "record.pause" => self.pause_recording(on(a, "on")),
            "record.stop" => self.stop_recording(),

            "take.play" => {
                let Some(t) = self.take(a) else { return Some(Err("That recording no longer exists.".into())) };
                let (p, s) = (t.path.clone(), t.seconds);
                self.play_take(p, s, a["at"].as_f64().unwrap_or(0.0) as f32, on(a, "mic"));
            }
            "take.toBoard" => {
                let Some(t) = self.take(a) else { return Some(Err("That recording no longer exists.".into())) };
                let p = t.path.clone();
                self.add_sounds(vec![p], None);
            }
            "take.stop" => self.engine.stop(TAKE),
            "take.pause" => self.engine.pause(TAKE, on(a, "on")),
            "take.seek" => self.seek_take(a["seconds"].as_f64().unwrap_or(0.0) as f32),
            "take.crop" => return self.crop_take(a, id),
            "take.reveal" => {
                if let Some(t) = self.take(a) {
                    win::reveal(&t.path.clone());
                }
            }
            "take.rename" => {
                let n = safe_name(&text(a, "name"));
                let Some(t) = self.take(a) else { return Some(Err("That recording no longer exists.".into())) };
                let ext = t.path.extension().unwrap_or_default().to_string_lossy().to_string();
                let to = free_path(t.path.parent().unwrap_or(Path::new(".")), &n, &ext);
                if t.name != n {
                    tri!(std::fs::rename(&t.path, &to).map_err(|e| format!("The recording couldn't be renamed: {e}")));
                    t.name = to.file_stem().unwrap_or_default().to_string_lossy().into();
                    let old = std::mem::replace(&mut t.path, to);
                    self.engine.forget(&old);
                    self.takes_changed();
                }
            }
            "take.delete" => {
                let Some(t) = self.take(a) else { return ok };
                let (i, p) = (t.id, t.path.clone());
                self.engine.stop(TAKE);
                self.engine.forget(&p);
                if p.exists() {
                    tri!(win::recycle(&p));
                }
                self.store.takes.retain(|t| t.id != i);
                if self.store.settings.hotkeys.remove(&format!("take:{i}")).is_some() {
                    self.store.dirty.settings = true;
                    self.hotkeys().set(&self.store.settings.hotkeys);
                    self.emit("hotkeys", json!(self.store.settings.hotkeys));
                }
                self.takes_changed();
            }
            "take.export" => {
                let fmt: Format = tri!(parse(&a["format"]));
                let kbps = self.store.settings.recording.kbps;
                let Some(t) = self.take(a) else { return Some(Err("That recording no longer exists.".into())) };
                let (from, name, id) = (t.path.clone(), t.name.clone(), id.clone());
                self.work(
                    move || {
                        let to = rfd::FileDialog::new().set_title("Export recording").set_file_name(format!("{name}.{}", fmt.ext())).add_filter(fmt.ext().to_uppercase(), &[fmt.ext()]).save_file()?;
                        if to == from {
                            return Some(Err("Choose another name: this is the recording itself.".to_string()));
                        }
                        Some(sounds::convert(&from, &to, fmt, kbps))
                    },
                    move |app, r| app.reply(&id, r.unwrap_or(Err(String::new())).map(|_| Value::Null)),
                );
                return None;
            }

            "driver.install" => {
                if self.busy_driver {
                    return Some(Err("The driver setup is already running.".into()));
                }
                self.busy_driver = true;
                let (p, dir, id) = (self.proxy.clone(), self.store.dir.join("driver"), id.clone());
                self.work(
                    move || {
                        driver::install(&dir, |s| {
                            let s = s.to_string();
                            let _ = p.send_event(Ev::Do(Box::new(move |a| a.emit("driver", json!(s)))));
                        })
                    },
                    move |app, r| {
                        app.busy_driver = false;
                        app.engine.refresh();
                        app.reply(&id, r.map(|o| json!(match o {
                            driver::Outcome::Installed => "installed",
                            driver::Outcome::Restart => "restart",
                            driver::Outcome::Declined => "declined",
                        })));
                    },
                );
                return None;
            }

            "update.check" => {
                let (id, dir) = (id.clone(), self.store.dir.clone());
                self.work(move || update::check(&dir), move |app, r| app.reply(&id, r.map(|r| json!(r))));
                return None;
            }
            "update.install" => {
                let r: update::Release = tri!(parse(a));
                let (id, dir) = (id.clone(), self.store.dir.clone());
                self.work(move || update::fetch(&dir, &r), move |app, r| match r {
                    Ok(f) => {
                        win::open(&f.to_string_lossy());
                        app.quit = true;
                    }
                    Err(e) => app.reply(&id, Err(e)),
                });
                return None;
            }
            _ => return Some(Err(format!("Unknown command {cmd}"))),
        }
        ok
    }

    fn meters(&mut self) -> Value {
        let playing = self.positions();
        let (m, t, o) = (&self.engine.shared.meters, &self.engine.shared.tape, &self.engine.shared.out);
        let delay = m.latency.load(Relaxed) + m.mic_period.load(Relaxed) + o[0].queued.load(Relaxed);
        json!({
            "in": m.input.take(), "heard": m.heard.take(), "voice": m.voice.take(), "out": m.output.take(), "sounds": m.sounds.take(), "reduction": m.reduction.get(),
            "load": m.load.get(), "loadMax": m.load_max.take(), "gate": m.gate_open.load(Relaxed),
            "talking": m.talking.load(Relaxed), "clipped": m.clipped.load(Relaxed), "delay": delay as f32 / 48.0,
            "underruns": o[0].underruns.load(Relaxed), "replay": t.replay_frames.load(Relaxed) as f32 / 48_000.0,
            "rec": t.rec_frames.load(Relaxed) as f32 / 48_000.0, "recording": t.recording.load(Relaxed), "paused": t.paused.load(Relaxed), "clip": self.taking.as_ref().is_some_and(|t| t.clip),
            "playing": playing,
        })
    }

    /// Settings changed. `tell` updates the interface when it was not the one asking.
    pub fn audio_changed(&mut self, tell: bool) {
        self.engine.configure(self.store.settings.audio.clone());
        self.store.dirty.settings = true;
        self.sync_tray();
        if tell {
            self.emit("audio", json!(self.store.settings.audio));
        }
    }

    fn saved_changed(&mut self) {
        self.store.dirty.settings = true;
        self.emit("saved.voices", json!(self.store.settings.saved));
    }

    /// Load a saved voice into the editor. Its key pressed again switches it off.
    fn use_voice(&mut self, id: u64) {
        let Some(p) = self.store.settings.saved.iter().find(|v| v.id == id).map(|v| v.params) else { return };
        let c = &mut self.store.settings.audio;
        c.voice_on = !(c.voice_on && c.voice == p);
        c.voice = p;
        self.audio_changed(true);
    }

    /// A shortcut, or a tray menu entry.
    pub fn action(&mut self, a: &str, down: bool) {
        if a == "talk" {
            return self.engine.talk(down);
        }
        if !down {
            return;
        }
        if let Some(i) = a.strip_prefix("sound:").and_then(|i| i.parse().ok()) {
            return self.play_sound(i, false);
        }
        if let Some(i) = a.strip_prefix("take:").and_then(|i| i.parse::<u64>().ok()) {
            // The same key stops it again.
            if self.engine.playing().iter().any(|p| p.0 == TAKE) {
                return self.engine.stop(TAKE);
            }
            if let Some((p, s)) = self.store.takes.iter().find(|t| t.id == i).map(|t| (t.path.clone(), t.seconds)) {
                self.play_take(p, s, 0.0, true);
            }
            return;
        }
        if let Some(i) = a.strip_prefix("voice:").and_then(|i| i.parse().ok()) {
            self.use_voice(i);
            return self.voice_note();
        }
        match a {
            "toggleVoice" => {
                self.store.settings.audio.voice_on ^= true;
                self.audio_changed(true);
                self.voice_note();
            }
            "mute" => {
                self.store.settings.audio.muted ^= true;
                self.audio_changed(true);
                match self.store.settings.audio.muted {
                    true => self.note(Icon::Muted, "Microphone muted", "Friends still hear your sounds"),
                    false => self.note(Icon::Mic, "Microphone on", ""),
                }
            }
            "hearSelf" => {
                self.store.settings.audio.monitor_voice ^= true;
                self.audio_changed(true);
                let on = self.store.settings.audio.monitor_voice;
                self.note(if on { Icon::Voice } else { Icon::Off }, if on { "You hear yourself" } else { "You no longer hear yourself" }, "");
            }
            "stopSounds" => self.engine.stop_all(),
            "toggleReplay" => {
                let on = !self.store.settings.replay.on;
                self.switch_replay(on);
                match on {
                    true => self.note(Icon::Replay, "Instant replay on", &format!("Keeping the last {}", length(self.store.settings.replay.seconds))),
                    false => self.note(Icon::Off, "Instant replay off", ""),
                }
            }
            "saveReplay" => self.save_replay(false),
            "replayToBoard" => self.save_replay(true),
            "playReplay" => {
                if let Some(i) = self.store.takes.iter().filter(|t| t.kind == "replay").max_by_key(|t| t.created).map(|t| t.id) {
                    self.action(&format!("take:{i}"), true);
                }
            }
            "record" => {
                if self.engine.shared.tape.recording.load(Relaxed) {
                    self.stop_recording()
                } else {
                    self.start_recording(false)
                }
            }
            "pauseRecord" => {
                if self.engine.shared.tape.recording.load(Relaxed) {
                    self.pause_recording(!self.engine.shared.tape.paused.load(Relaxed));
                }
            }
            "recordSound" => self.toggle_clip(),
            "gaming" => self.hide_soon(),
            _ => {}
        }
    }

    fn voice_note(&self) {
        let (a, l) = (&self.store.settings.audio, &self.store.settings.saved);
        if !a.voice_on {
            return self.note(Icon::Off, "Your normal voice", "");
        }
        match l.iter().find(|v| v.params == a.voice) {
            Some(v) => self.note(Icon::Voice, &v.name, "Voice on"),
            None => self.note(Icon::Voice, "Changed voice on", ""),
        }
    }

    fn switch_replay(&mut self, on: bool) {
        self.store.settings.replay.on = on;
        self.store.dirty.settings = true;
        self.apply_replay();
        self.sync_tray();
        self.emit("replay", json!(self.store.settings.replay));
    }

    /// "Ctrl + Alt + C to stop", or nothing without a key
    fn key_hint(&self, action: &str, then: &str) -> String {
        self.store.settings.hotkeys.get(action).map(|c| format!("{} {then}", crate::hotkeys::name(c))).unwrap_or_default()
    }

    fn overlay_example(&self) {
        let a = &self.store.settings.app;
        let c = |s: &str| u32::from_str_radix(s.trim_start_matches('#').get(0..6).unwrap_or(""), 16).unwrap_or(0x7c8cff);
        self.overlay.show(crate::overlay::Note { icon: Icon::Replay, title: "Saved the last 30 seconds".into(), detail: "This is how it looks over a game".into(), colours: [c(&a.background), c(&a.text), c(&a.accent)], fade: !a.low_power });
    }

    fn play_sound(&mut self, id: u64, private: bool) {
        let mode = self.store.settings.ui["soundMode"].as_str().unwrap_or("restart").to_string();
        let Some(s) = self.store.boards.find(id) else { return };
        let (file, gain, looped) = (s.file.clone(), s.volume + s.level, s.looped);
        s.plays += 1;
        self.store.dirty.boards = true;
        if mode != "overlap" {
            let playing = self.engine.playing().iter().any(|p| p.0 == id);
            self.engine.stop(id);
            if playing && mode == "toggle" {
                return;
            }
        }
        let p = self.store.sound_path(&file);
        self.engine.play(id, &p, gain, looped, !private);
    }

    /// Give starter sounds from an older version their new recording. Keys, volume and
    /// names stay. Starter sounds that no longer exist are taken off the soundboards.
    pub fn renew_starter(&mut self) {
        let dir = self.store.dir.join("sounds");
        let mut gone = Vec::new();
        for b in &mut self.store.boards.boards {
            b.sounds.retain_mut(|x| {
                if x.starter.is_empty() {
                    return true;
                }
                let old = dir.join(&x.file);
                let Some(s) = STARTER.iter().find(|s| s.name == x.starter) else {
                    gone.push(format!("sound:{}", x.id));
                    let _ = std::fs::remove_file(old);
                    return false;
                };
                // A new file name, so that nothing keeps showing or playing the old one.
                let file = format!("{}.mp3", new_id());
                let to = dir.join(&file);
                if std::fs::write(&to, s.data).is_ok() {
                    if let Ok(p) = sounds::probe(&to) {
                        (x.file, x.level, x.seconds, x.peaks) = (file, p.gain_db, p.seconds, p.peaks);
                        let _ = std::fs::remove_file(old);
                    }
                }
                true
            });
        }
        self.store.settings.hotkeys.retain(|k, _| !gone.contains(k));
        self.store.dirty.boards = true;
        self.store.dirty.settings = true;
    }

    /// Put the starter sounds on the soundboard, leaving out those already there.
    pub fn add_starter(&mut self) {
        let b = self.store.boards.active();
        let board = b.id;
        let have: Vec<String> = b.sounds.iter().map(|s| s.starter.clone()).collect();
        let dir = self.store.dir.join("sounds");
        self.work(
            move || {
                STARTER.iter().filter(|s| !have.iter().any(|h| h == s.name)).filter_map(|s| {
                    let id = new_id();
                    let file = format!("{id}.mp3");
                    let to = dir.join(&file);
                    std::fs::write(&to, s.data).ok()?;
                    let p = sounds::probe(&to).ok()?;
                    Some(Sound { id, name: s.name.into(), file, category: s.category.into(), favourite: s.favourite, level: p.gain_db, seconds: p.seconds, peaks: p.peaks, starter: s.name.into(), ..Default::default() })
                }).collect::<Vec<_>>()
            },
            move |app, l| {
                let n = l.len();
                if let Some(b) = app.store.boards.boards.iter_mut().find(|b| b.id == board) {
                    for s in l {
                        if !b.categories.contains(&s.category) {
                            b.categories.push(s.category.clone());
                        }
                        b.sounds.push(s);
                    }
                }
                app.store.dirty.boards = true;
                app.emit("boards", json!(app.store.boards));
                if n == 0 {
                    app.toast("ok", "All starter sounds are already here.");
                }
            },
        );
    }

    pub fn add_sounds(&mut self, files: Vec<PathBuf>, category: Option<String>) {
        self.add_files(files, category, false);
    }

    /// `ours` marks temporary files that are deleted once they are copied.
    fn add_files(&mut self, files: Vec<PathBuf>, category: Option<String>, ours: bool) {
        if files.is_empty() {
            return;
        }
        let (dir, board) = (self.store.dir.join("sounds"), self.store.boards.active().id);
        self.emit("adding", json!(files.len()));
        self.work(
            move || {
                let mut files = files;
                // A dropped folder stands for the files directly inside it.
                let inner: Vec<PathBuf> = files.iter().filter(|f| f.is_dir()).filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                files.retain(|f| f.is_file());
                files.extend(inner);
                files.into_iter().take(500).map(|f| {
                    let name = f.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    let p = sounds::probe(&f)?;
                    let id = new_id();
                    let ext = f.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                    // A copy of our own keeps working when the original is moved.
                    // Of a video only the sound is kept, which is far smaller.
                    let video = ["mp4", "mkv", "webm", "mov"].contains(&ext.as_str());
                    let file = if video { format!("{id}.flac") } else { format!("{id}.{}", safe_name(&ext)) };
                    let to = dir.join(&file);
                    if video {
                        sounds::crop(&f, &to, Format::Flac, 0, 0.0, f64::INFINITY).inspect_err(|_| {
                            let _ = std::fs::remove_file(&to);
                        })?;
                    } else {
                        std::fs::copy(&f, &to).map_err(|e| format!("\"{name}\" couldn't be copied: {e}"))?;
                    }
                    if ours {
                        let _ = std::fs::remove_file(&f);
                    }
                    Ok(Sound { id, name, file, category: category.clone().unwrap_or_default(), level: p.gain_db, seconds: p.seconds, peaks: p.peaks, ..Default::default() })
                }).collect::<Vec<Result<Sound, String>>>()
            },
            move |app, r| {
                let mut n = 0;
                let mut bad = Vec::new();
                for x in r {
                    match x {
                        Ok(s) => {
                            if let Some(b) = app.store.boards.boards.iter_mut().find(|b| b.id == board) {
                                b.sounds.push(s);
                                n += 1;
                            }
                        }
                        Err(e) => bad.push(e),
                    }
                }
                app.store.dirty.boards = true;
                app.emit("boards", json!(app.store.boards));
                app.emit("adding", json!(0));
                if n > 0 && ours {
                    let s = app.store.boards.boards.iter().flat_map(|b| &b.sounds).max_by_key(|s| s.id).map(|s| s.name.clone()).unwrap_or_default();
                    app.note(Icon::Sound, "Added to your soundboard", &s);
                } else if n > 0 {
                    app.toast("ok", &format!("Added {n} sound{}.", if n == 1 { "" } else { "s" }));
                }
                match bad.len() {
                    0 => {}
                    1 => app.problem(&bad[0]),
                    k => app.toast("error", &format!("{k} files couldn't be added. {}", bad[0])),
                }
            },
        );
    }

    /// Put a part of a clip on the soundboard. Only its sound is kept.
    fn sound_from_clip(&mut self, a: &Value, id: &Value) -> Option<R> {
        let (from, to, path) = (a["from"].as_f64().unwrap_or(0.0), a["to"].as_f64().unwrap_or(0.0), PathBuf::from(text(a, "path")));
        if to - from < 0.1 {
            return Some(Err("Keep at least a tenth of a second.".into()));
        }
        if to - from > sounds::MAX_SECONDS as f64 {
            return Some(Err("Sounds can be up to 15 minutes long. Keep a shorter part.".into()));
        }
        let name: String = text(a, "name").trim().chars().take(80).collect();
        let (dir, board, id, category) = (self.store.dir.join("sounds"), self.store.boards.active().id, id.clone(), text(a, "category").to_string());
        self.work(
            move || -> Result<Sound, String> {
                let id = new_id();
                let file = format!("{id}.flac");
                let new = dir.join(&file);
                let p = sounds::crop(&path, &new, Format::Flac, 0, from, to).and_then(|_| sounds::probe(&new)).inspect_err(|_| {
                    let _ = std::fs::remove_file(&new);
                })?;
                Ok(Sound { id, name: if name.is_empty() { "Medal clip".into() } else { name }, file, category, level: p.gain_db, seconds: p.seconds, peaks: p.peaks, ..Default::default() })
            },
            move |app, r| {
                let r = r.and_then(|s| {
                    let b = app.store.boards.boards.iter_mut().find(|b| b.id == board).ok_or("That soundboard no longer exists.")?;
                    b.sounds.push(s);
                    app.store.dirty.boards = true;
                    app.emit("boards", json!(app.store.boards));
                    Ok(Value::Null)
                });
                app.reply(&id, r);
            },
        );
        None
    }

    pub fn apply_replay(&self) {
        let r = &self.store.settings.replay;
        self.engine.replay(r.on.then_some((r.seconds, r.sources)));
    }

    /// Remember a finished file, with its length and waveform.
    fn finished(&mut self, path: PathBuf, kind: &'static str) {
        self.work(
            move || {
                let p = sounds::probe_any(&path).ok();
                Take::of(path, kind, p)
            },
            move |app, t| {
                if kind == "replay" && t.peaks.iter().all(|p| *p == 0) {
                    app.note(Icon::Replay, "Saved, but it is silent", "Nothing was playing on this PC");
                }
                app.store.takes.insert(0, t);
                app.takes_changed();
            },
        );
    }

    /// Play a recording from any place in it.
    fn play_take(&mut self, path: PathBuf, seconds: f32, at: f32, mic: bool) {
        self.engine.stop(TAKE);
        if let Some(b) = self.listen.buf.take() {
            b.cancel.store(true, Relaxed);
        }
        let at = at.clamp(0.0, seconds.max(0.0));
        let mut l = Listen { path: path.clone(), seconds, base: 0.0, last: 0.0, mic, buf: None };
        if seconds <= sounds::MAX_SECONDS as f32 {
            self.engine.play(TAKE, &path, 0.0, false, mic);
            if at > 0.0 {
                self.engine.seek(TAKE, at);
            }
        } else {
            let p = self.proxy.clone();
            let b = sounds::load_at(&path, at as f64, move |e| {
                let _ = p.send_event(Ev::Notice(vv_engine::Notice::Error(e)));
            });
            self.engine.play_buffer(TAKE, b.clone(), 0.0, false, mic);
            l.base = at;
            l.buf = Some(b);
        }
        self.listen = l;
    }

    fn seek_take(&mut self, to: f32) {
        let l = &self.listen;
        let long = l.buf.is_some();
        if !long || (to >= l.base && to < l.base + sounds::MAX_SECONDS as f32) {
            return self.engine.seek(TAKE, to - l.base);
        }
        let held = self.engine.playing().iter().any(|p| p.0 == TAKE && p.2);
        let (path, seconds, mic) = (l.path.clone(), l.seconds, l.mic);
        self.play_take(path, seconds, to, mic);
        if held {
            self.engine.pause(TAKE, true);
        }
    }

    /// Everything that plays, with places in recordings counted from their start.
    fn positions(&mut self) -> Vec<(u64, f32, bool)> {
        let mut l = self.engine.playing();
        match l.iter_mut().find(|p| p.0 == TAKE) {
            Some(p) => {
                self.listen.last = p.1;
                p.1 += self.listen.base;
            }
            // The part in memory is over but the recording is not.
            None if self.listen.buf.is_some() && self.listen.last > sounds::MAX_SECONDS as f32 - 0.5 => {
                let (at, path, seconds, mic) = (self.listen.base + sounds::MAX_SECONDS as f32 + 0.5, self.listen.path.clone(), self.listen.seconds, self.listen.mic);
                self.listen.last = 0.0;
                if at < seconds - 0.1 {
                    self.play_take(path, seconds, at, mic);
                }
            }
            None => {}
        }
        l
    }

    /// Keep only a part of a recording, as a new one or in place of the old one.
    fn crop_take(&mut self, a: &Value, id: &Value) -> Option<R> {
        let (from, to, copy) = (a["from"].as_f64().unwrap_or(0.0), a["to"].as_f64().unwrap_or(0.0), on(a, "copy"));
        let Some(t) = self.take(a).cloned() else { return Some(Err("That recording no longer exists.".into())) };
        if !t.path.exists() {
            return Some(Err("That recording has been moved or deleted.".into()));
        }
        if to - from < 0.1 {
            return Some(Err("Keep at least a tenth of a second.".into()));
        }
        self.engine.stop(TAKE);
        let ext = t.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let fmt = [Format::Wav, Format::Flac, Format::Mp3, Format::M4a].into_iter().find(|f| f.ext() == ext).unwrap_or(Format::Flac);
        let dir = t.path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let new = free_path(&dir, &format!("{} cropped", t.name), fmt.ext());
        let id = id.clone();
        self.work(
            move || -> Result<Take, String> {
                let r = sounds::crop(&t.path, &new, fmt, 320, from, to).and_then(|_| sounds::probe_any(&new));
                let p = r.inspect_err(|_| {
                    let _ = std::fs::remove_file(&new);
                })?;
                if copy {
                    return Ok(Take::of(new, &t.kind, Some(p)));
                }
                // The full version goes to the Recycle Bin only once the short one is complete.
                if let Err(e) = win::recycle(&t.path) {
                    let _ = std::fs::remove_file(&new);
                    return Err(e);
                }
                let path = if std::fs::rename(&new, &t.path).is_ok() { t.path } else { new };
                Ok(Take { id: t.id, created: t.created, ..Take::of(path, &t.kind, Some(p)) })
            },
            move |app, r| {
                let r = r.map(|t| {
                    app.engine.forget(&t.path);
                    match app.store.takes.iter_mut().find(|x| x.id == t.id) {
                        Some(x) => *x = t,
                        None => app.store.takes.insert(0, t),
                    }
                    app.takes_changed();
                    Value::Null
                });
                app.reply(&id, r);
            },
        );
        None
    }

    fn takes_changed(&mut self) {
        self.store.dirty.takes = true;
        self.emit("takes", json!(self.store.takes));
    }

    fn take(&mut self, a: &Value) -> Option<&mut Take> {
        let i = a["id"].as_u64()?;
        self.store.takes.iter_mut().find(|t| t.id == i)
    }

    fn save_replay(&mut self, clip: bool) {
        let r = self.store.settings.replay.clone();
        if !r.on {
            // Asking for it is the best sign that it is wanted.
            self.switch_replay(true);
            return self.note(Icon::Replay, "Instant replay was off", "It is on now, so the next one will work");
        }
        let have = (self.engine.shared.tape.replay_frames.load(Relaxed) / 48_000) as u32;
        let what = format!("Saved the last {}", length(have.min(r.seconds)));
        let name = stamp(&self.store.settings.recording.pattern, "Replay");
        let (path, fmt) = if clip { (self.clip_path("Replay"), Format::Flac) } else { (free_path(&self.store.record_folder(), &name, r.format.ext()), r.format) };
        let p = self.proxy.clone();
        self.engine.save_replay(path, fmt, 320, r.seconds, Box::new(move |r| {
            let _ = p.send_event(Ev::Do(Box::new(move |app| match r {
                Ok(f) if clip => app.add_clip(f),
                Ok(f) => {
                    app.note(Icon::Replay, &what, "You find it under Instant replay");
                    app.finished(f, "replay");
                }
                Err(e) => app.problem(&e),
            })));
        }));
    }

    /// A short-lived file whose name becomes the name of the sound.
    fn clip_path(&mut self, kind: &str) -> PathBuf {
        let dir = self.store.dir.join("clips");
        let _ = std::fs::create_dir_all(&dir);
        let used: Vec<String> = self.store.boards.boards.iter().flat_map(|b| &b.sounds).map(|s| s.name.clone()).collect();
        let name = (1..).map(|i| format!("{kind} {i}")).find(|n| !used.contains(n)).unwrap_or_default();
        let p = dir.join(format!("{name}.flac"));
        let _ = std::fs::remove_file(&p);
        p
    }

    fn add_clip(&mut self, f: PathBuf) {
        self.add_files(vec![f], None, true);
    }

    /// Record a new sound; the same key or button finishes it.
    fn toggle_clip(&mut self) {
        if !self.engine.shared.tape.recording.load(Relaxed) {
            self.start_recording(true);
        } else if self.taking.as_ref().is_some_and(|t| t.clip) {
            self.stop_recording();
        } else {
            self.problem("A recording is already running. Stop it first, then record a sound");
        }
    }

    fn start_recording(&mut self, clip: bool) {
        // A second press before the recorder has answered would only confuse it.
        if self.taking.as_ref().is_some_and(|t| !t.started) {
            return;
        }
        if !self.engine.shared.tape.recording.load(Relaxed) {
            self.keep_unfinished();
        }
        let r = self.store.settings.recording.clone();
        let name = stamp(&r.pattern, "Recording");
        let (path, fmt, src) = if clip { (self.clip_path("My sound"), Format::Flac, r.clip) } else { (free_path(&self.store.record_folder(), &name, r.format.ext()), r.format, r.sources) };
        let p = self.proxy.clone();
        self.taking = Some(Taking { path: path.clone(), name, clip, started: false });
        self.engine.record(path, fmt, r.kbps, src, Box::new(move |r| {
            let _ = p.send_event(Ev::Do(Box::new(move |app| {
                match r {
                    Ok(_) => {
                        app.taking.iter_mut().for_each(|t| t.started = true);
                        match clip {
                            true => app.note(Icon::Record, "Recording a sound", &app.key_hint("recordSound", "to finish")),
                            false => app.note(Icon::Record, "Recording started", &app.key_hint("record", "to stop")),
                        }
                    }
                    Err(e) => {
                        app.taking = None;
                        app.problem(&e);
                    }
                }
                app.sync_tray();
            })));
        }));
    }

    fn pause_recording(&mut self, on: bool) {
        self.engine.pause_recording(on);
        match on {
            true => self.note(Icon::Pause, "Recording paused", &self.key_hint("pauseRecord", "to go on")),
            false => self.note(Icon::Record, "Recording again", ""),
        }
    }

    fn stop_recording(&mut self) {
        let p = self.proxy.clone();
        let clip = self.taking.take().is_some_and(|t| t.clip);
        let sec = (self.engine.shared.tape.rec_frames.load(Relaxed) / 48_000) as u32;
        self.engine.stop_recording(Box::new(move |r| {
            let _ = p.send_event(Ev::Do(Box::new(move |app| {
                match r {
                    Ok(f) if clip => app.add_clip(f),
                    Ok(f) => {
                        app.note(Icon::Done, "Recording saved", &format!("{}:{:02} long", sec / 60, sec % 60));
                        app.finished(f, "recording");
                    }
                    Err(e) => app.problem(&e),
                }
                app.sync_tray();
            })));
        }));
    }

    /// List a recording that ended without being stopped: the app was closed, or
    /// the disk was full. What was recorded until then is a complete file.
    pub fn keep_unfinished(&mut self) {
        let Some(t) = self.taking.take().filter(|t| t.started) else { return };
        let mut path = t.path;
        let Ok(p) = sounds::probe_any(&path) else { return };
        if t.clip {
            let dir = self.store.record_folder();
            let to = free_path(&dir, &path.file_stem().unwrap_or_default().to_string_lossy(), "flac");
            if std::fs::create_dir_all(&dir).is_ok() && std::fs::copy(&path, &to).is_ok() {
                let _ = std::fs::remove_file(&path);
                path = to;
            }
        }
        self.store.takes.insert(0, Take::of(path, "recording", Some(p)));
        self.takes_changed();
        let _ = self.store.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_pattern() {
        let n = stamp("My/{type} {date}", "Replay");
        assert!(n.starts_with("My-Replay 20"), "{n}");
    }
}
