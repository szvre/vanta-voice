//! Everything that survives a restart, as readable JSON files.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vv_engine::config::AudioConfig;
use vv_engine::encode::Format;
use vv_engine::tape::Sources;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Combo {
    /// 1 Ctrl, 2 Shift, 4 Alt, 8 Win
    pub mods: u8,
    pub vk: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Replay {
    pub on: bool,
    pub seconds: u32,
    pub sources: Sources,
    pub format: Format,
}
impl Default for Replay {
    fn default() -> Self {
        Self { on: true, seconds: 30, sources: Sources::default(), format: Format::Mp3 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Recording {
    pub sources: Sources,
    pub format: Format,
    pub kbps: u32,
    pub folder: String,
    pub pattern: String,
    /// What a sound recorded straight into the soundboard is made of
    pub clip: Sources,
}
impl Default for Recording {
    fn default() -> Self {
        Self { sources: Sources { mic: false, voice: true, sounds: true, system: false }, format: Format::Flac, kbps: 256, folder: String::new(), pattern: "{type} {date} {time}".into(),
            clip: Sources { mic: false, voice: true, sounds: false, system: false } }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppPrefs {
    pub close_to_tray: bool,
    pub start_hidden: bool,
    pub low_power: bool,
    /// Small messages over games
    pub popups: bool,
    pub setup_done: bool,
    pub background: String,
    pub text: String,
    pub accent: String,
    pub zoom: f64,
    pub window: [i32; 2],
    /// Where Medal's clips are, empty to find them by itself
    pub medal_folder: String,
}
impl Default for AppPrefs {
    fn default() -> Self {
        Self { close_to_tray: true, start_hidden: false, low_power: false, popups: true, setup_done: false, background: "#0c0d12".into(), text: "#e9ebf2".into(), accent: "#7c8cff".into(), zoom: 1.0, window: [1240, 800], medal_folder: String::new() }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Saved {
    pub id: u64,
    pub name: String,
    pub params: vv_dsp::params::VoiceParams,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub audio: AudioConfig,
    /// Voices the user made in the editor
    pub saved: Vec<Saved>,
    pub hotkeys: BTreeMap<String, Combo>,
    pub replay: Replay,
    pub recording: Recording,
    pub app: AppPrefs,
    /// Which one-time additions this copy already got
    pub added: u32,
    /// Belongs to the interface; stored without looking inside
    pub ui: Value,
}
impl Default for Settings {
    fn default() -> Self {
        let key = |mods, vk| Combo { mods, vk };
        let hotkeys = [
            ("toggleVoice", key(5, 0x56)),
            ("mute", key(5, 0x4D)),
            ("stopSounds", key(5, 0x53)),
            ("saveReplay", key(5, 0x52)),
            ("record", key(5, 0x43)),
            ("recordSound", key(5, 0x42)),
        ];
        Self {
            audio: AudioConfig::default(),
            saved: Vec::new(),
            hotkeys: hotkeys.into_iter().map(|(a, c)| (a.to_string(), c)).collect(),
            replay: Replay::default(),
            recording: Recording::default(),
            app: AppPrefs::default(),
            added: 0,
            ui: Value::Null,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sound {
    pub id: u64,
    pub name: String,
    /// File name inside the sounds folder
    pub file: String,
    pub category: String,
    pub volume: f32,
    /// Brings every sound to the same loudness
    pub level: f32,
    pub looped: bool,
    pub favourite: bool,
    pub seconds: f32,
    pub peaks: Vec<u8>,
    pub plays: u32,
    /// Name of the starter sound this came from
    pub starter: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Board {
    pub id: u64,
    pub name: String,
    pub categories: Vec<String>,
    pub sounds: Vec<Sound>,
}
impl Default for Board {
    fn default() -> Self {
        Self { id: 1, name: "Main".into(), categories: Vec::new(), sounds: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Boards {
    pub active: u64,
    pub boards: Vec<Board>,
}
impl Default for Boards {
    fn default() -> Self {
        Self { active: 1, boards: vec![Board::default()] }
    }
}
impl Boards {
    pub fn active(&mut self) -> &mut Board {
        if self.boards.is_empty() {
            self.boards.push(Board::default());
        }
        let i = self.boards.iter().position(|b| b.id == self.active).unwrap_or(0);
        self.active = self.boards[i].id;
        &mut self.boards[i]
    }
    pub fn find(&mut self, id: u64) -> Option<&mut Sound> {
        self.boards.iter_mut().flat_map(|b| &mut b.sounds).find(|s| s.id == id)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Take {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub kind: String,
    pub seconds: f32,
    /// Seconds since 1970
    pub created: u64,
    pub bytes: u64,
    pub peaks: Vec<u8>,
}

impl Take {
    pub fn of(path: PathBuf, kind: &str, p: Option<vv_engine::sounds::Probe>) -> Self {
        Self {
            id: new_id(),
            name: path.file_stem().unwrap_or_default().to_string_lossy().into(),
            kind: kind.into(),
            seconds: p.as_ref().map_or(0.0, |p| p.seconds),
            peaks: p.map(|p| p.peaks).unwrap_or_default(),
            created: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            bytes: std::fs::metadata(&path).map_or(0, |m| m.len()),
            path,
        }
    }
}

#[derive(Default)]
pub struct Dirty {
    pub settings: bool,
    pub boards: bool,
    pub takes: bool,
}

pub struct Store {
    pub dir: PathBuf,
    pub settings: Settings,
    pub boards: Boards,
    pub takes: Vec<Take>,
    pub dirty: Dirty,
    /// Problems found while loading, shown once
    pub notes: Vec<String>,
}

fn load<T: DeserializeOwned + Default>(p: &Path, notes: &mut Vec<String>) -> T {
    let read = |p: &Path| std::fs::read(p).ok().map(|b| serde_json::from_slice::<T>(&b));
    match read(p) {
        Some(Ok(v)) => v,
        None => T::default(),
        Some(Err(_)) => {
            // Keep the damaged file for the user and fall back to the last good copy.
            let _ = std::fs::copy(p, p.with_extension("damaged.json"));
            let n = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
            match read(&p.with_extension("backup.json")) {
                Some(Ok(v)) => {
                    notes.push(format!("The saved {n} were damaged, so the last backup was used."));
                    v
                }
                _ => {
                    notes.push(format!("The saved {n} were damaged and had to be reset. The old file was kept as {n}.damaged.json."));
                    T::default()
                }
            }
        }
    }
}

fn save<T: Serialize>(p: &Path, v: &T) -> std::io::Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    if p.exists() {
        let _ = std::fs::copy(p, p.with_extension("backup.json"));
    }
    std::fs::rename(&tmp, p)
}

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(dir.join("sounds"));
        let mut notes = Vec::new();
        let mut settings: Settings = load(&dir.join("settings.json"), &mut notes);
        settings.audio = settings.audio.sanitized();
        settings.replay.seconds = settings.replay.seconds.clamp(5, 600);
        settings.app.zoom = if settings.app.zoom.is_finite() { settings.app.zoom.clamp(0.7, 1.6) } else { 1.0 };
        settings.saved.iter_mut().for_each(|v| v.params = v.params.sanitized());
        // Shortcuts of the preset voices, which are gone since version 1.5.0. Their keys are free again.
        let mine: Vec<String> = settings.saved.iter().map(|v| format!("voice:{}", v.id)).collect();
        settings.hotkeys.retain(|a, _| a != "nextVoice" && a != "prevVoice" && (!a.starts_with("voice:") || mine.contains(a)));
        let boards = load(&dir.join("soundboards.json"), &mut notes);
        let mut takes: Vec<Take> = load(&dir.join("recordings.json"), &mut notes);
        takes.retain(|t| t.path.exists());
        Self { settings, boards, takes, dirty: Dirty::default(), notes, dir }
    }

    /// Shortcuts that came with an update, for people who already had settings.
    /// Never takes a combination that is in use.
    pub fn new_shortcuts(&mut self) {
        // Midnight was the look everybody started with, so it was not a choice.
        if self.settings.ui["theme"] == "midnight" {
            self.settings.ui["theme"] = "vanta".into();
        }
        let h = &mut self.settings.hotkeys;
        for a in ["record", "recordSound"] {
            if let Some(c) = Settings::default().hotkeys.remove(a) {
                if !h.contains_key(a) && !h.values().any(|x| *x == c) {
                    h.insert(a.into(), c);
                }
            }
        }
    }

    /// Version 1.6.0: instant replay is on and holds what the user hears, not the
    /// user. The recording of the old voice test has no use any more.
    pub fn renew_replay(&mut self) {
        let r = &mut self.settings.replay;
        r.on = true;
        r.sources = Sources::default();
        let _ = std::fs::remove_file(self.dir.join("voice-sample.pcm"));
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.settings || self.dirty.boards || self.dirty.takes
    }

    pub fn flush(&mut self) -> Result<(), String> {
        let d = std::mem::take(&mut self.dirty);
        let mut r = Ok(());
        if d.settings {
            r = r.and(save(&self.dir.join("settings.json"), &self.settings));
        }
        if d.boards {
            r = r.and(save(&self.dir.join("soundboards.json"), &self.boards));
        }
        if d.takes {
            r = r.and(save(&self.dir.join("recordings.json"), &self.takes));
        }
        r.map_err(|e| format!("Your settings couldn't be saved: {e}"))
    }

    pub fn sound_path(&self, file: &str) -> PathBuf {
        self.dir.join("sounds").join(file)
    }

    pub fn record_folder(&self) -> PathBuf {
        if self.settings.recording.folder.is_empty() {
            crate::win::music_folder().join("Vanta Voice")
        } else {
            PathBuf::from(&self.settings.recording.folder)
        }
    }
}

pub fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1000, |d| d.as_millis() as u64);
    LAST.fetch_max(now, Relaxed);
    LAST.fetch_add(1, Relaxed)
}

pub fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).take(120).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() { "Untitled".into() } else { t }
}

/// A path in `dir` that does not exist yet.
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let n = safe_name(name);
    (1..10_000)
        .map(|i| dir.join(if i == 1 { format!("{n}.{ext}") } else { format!("{n} ({i}).{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{n} {}.{ext}", new_id())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vv-test-{n}-{}", new_id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_survive_a_restart() {
        let d = dir("keep");
        let mut s = Store::open(d.clone());
        s.settings.audio.voice.pitch = 4.5;
        s.settings.saved.push(Saved { id: 9, name: "Mine".into(), params: s.settings.audio.voice });
        s.settings.hotkeys.insert("voice:9".into(), Combo { mods: 1, vk: 65 });
        s.settings.audio.gate_db = -33.0;
        s.settings.ui = serde_json::json!({"theme": "ocean"});
        s.boards.active().sounds.push(Sound { id: 5, name: "Hi".into(), ..Default::default() });
        s.dirty.settings = true;
        s.dirty.boards = true;
        s.flush().unwrap();
        let mut s = Store::open(d);
        assert_eq!((s.settings.audio.voice.pitch, s.settings.audio.gate_db), (4.5, -33.0));
        assert_eq!(s.settings.ui["theme"], "ocean");
        assert!(s.settings.saved[0].params.pitch == 4.5 && s.settings.hotkeys.contains_key("voice:9"));
        assert_eq!(s.boards.find(5).unwrap().name, "Hi");
        assert!(s.notes.is_empty());
    }

    #[test]
    fn damaged_files_fall_back_to_the_backup() {
        let d = dir("broken");
        let mut s = Store::open(d.clone());
        for v in [2.0, 3.0] {
            s.settings.audio.voice.pitch = v;
            s.dirty.settings = true;
            s.flush().unwrap();
        }
        std::fs::write(d.join("settings.json"), "{ half a fi").unwrap();
        let s = Store::open(d.clone());
        assert_eq!(s.settings.audio.voice.pitch, 2.0);
        assert_eq!(s.notes.len(), 1);
        assert!(d.join("settings.damaged.json").exists());
    }

    #[test]
    fn settings_of_the_voice_changer_still_open() {
        let d = dir("old");
        std::fs::write(d.join("settings.json"), r#"{"audio":{"voiceOn":true,"gateDb":-40,"baseF0":114.8},"voice":"president","draft":null,"accent":{"egirl":true},"favourites":["egirl"],
            "hotkeys":{"nextVoice":{"mods":5,"vk":39},"voice:egirl":{"mods":5,"vk":49},"sound:7":{"mods":5,"vk":50}}}"#).unwrap();
        let s = Store::open(d);
        assert!(s.notes.is_empty());
        assert_eq!((s.settings.audio.gate_db, s.settings.audio.voice.pitch), (-40.0, 0.0));
        assert_eq!(s.settings.hotkeys.keys().collect::<Vec<_>>(), ["sound:7"]);
    }

    #[test]
    fn an_update_switches_the_replay_to_what_you_hear() {
        let d = dir("replay");
        std::fs::write(d.join("voice-sample.pcm"), "old").unwrap();
        std::fs::write(d.join("settings.json"), r#"{"added":2,"replay":{"on":false,"seconds":60,"sources":{"mic":true,"voice":true,"sounds":true,"system":true},"format":"wav"}}"#).unwrap();
        let mut s = Store::open(d.clone());
        s.renew_replay();
        let r = &s.settings.replay;
        assert!(r.on && r.seconds == 60 && r.format == Format::Wav);
        assert_eq!(r.sources, Sources { mic: false, voice: false, sounds: true, system: true });
        assert!(!d.join("voice-sample.pcm").exists());
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(safe_name("a/b:c?. "), "a-b-c-");
        assert_eq!(safe_name("  "), "Untitled");
        assert!(!safe_name("..\\..\\x").contains('\\'));
    }
}
