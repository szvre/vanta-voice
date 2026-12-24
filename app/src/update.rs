//! Optional updates. A release build gets the address of a small JSON file:
//! {"version":"1.2.0","url":"https://...exe","sha256":"...","notes":"..."}
use crate::win;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const FEED: Option<&str> = option_env!("VANTA_VOICE_UPDATE_URL");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u32> { s.split('.').map(|x| x.trim().parse().unwrap_or(0)).collect() };
    p(a) > p(b)
}

/// None: this is the newest version.
pub fn check(work: &Path) -> Result<Option<Release>, String> {
    let url = FEED.ok_or("This build has no update address.")?;
    let f = work.join("update.json");
    win::download(url, &f)?;
    let r: Release = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("The update information couldn't be read.")?;
    Ok(newer(&r.version, crate::VERSION).then_some(r))
}

/// Download the installer and check it against the published fingerprint.
pub fn fetch(work: &Path, r: &Release) -> Result<PathBuf, String> {
    let f = work.join("Vanta-Voice-Update.exe");
    win::download(&r.url, &f)?;
    let b = std::fs::read(&f).map_err(|e| e.to_string())?;
    let h: String = Sha256::digest(&b).iter().map(|b| format!("{b:02x}")).collect();
    if !h.eq_ignore_ascii_case(r.sha256.trim()) {
        let _ = std::fs::remove_file(&f);
        return Err("The update didn't match its fingerprint and was deleted.".into());
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions_compare_by_number() {
        assert!(super::newer("0.10.0", "0.9.9"));
        assert!(!super::newer("1.0.0", "1.0.0"));
        assert!(!super::newer("0.1.0", "0.2.0"));
    }
}
