//! Guided setup of VB-CABLE, the signed virtual audio driver by VB-Audio.
//! Vanta Voice does not ship it: it is downloaded from its maker when the user
//! asks for it, checked, and installed with VB-Audio's own installer.
use crate::win::{self, Ran};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vv_engine::devices::{self, Defaults};

pub const URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip";
pub const PAGE: &str = "https://vb-audio.com/Cable/";

pub enum Outcome {
    Installed,
    /// Setup finished but Windows shows the device only after a restart
    Restart,
    Declined,
}

/// Download, unpack and check. Nothing is started here.
fn fetch(dir: &Path, step: &impl Fn(&str)) -> Result<PathBuf, String> {
    step("download");
    let zip = dir.join("pack.zip");
    win::download(URL, &zip)?;
    let out = dir.join("files");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    // tar.exe is part of Windows 10 and later and reads zip files.
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = std::process::Command::new(format!(r"{sys}\System32\tar.exe"));
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    let ok = c.arg("-xf").arg(&zip).arg("-C").arg(&out).status().is_ok_and(|s| s.success());
    let setup = out.join("VBCABLE_Setup_x64.exe");
    if !ok || !setup.exists() {
        return Err("The driver package couldn't be unpacked.".into());
    }
    step("verify");
    let who = win::signer(&setup)?;
    if !who.to_uppercase().contains("BUREL") {
        return Err(format!("The driver package is signed by \"{who}\" instead of VB-Audio, so it was not started."));
    }
    Ok(setup)
}

pub fn install(work: &Path, step: impl Fn(&str)) -> Result<Outcome, String> {
    devices::com();
    let before = Defaults::read();
    let dir = work.join(format!("vbcable-{}", crate::store::new_id()));
    let ran = fetch(&dir, &step).and_then(|setup| {
        step("install");
        win::run_elevated(&setup)
    });
    let _ = std::fs::remove_dir_all(&dir);
    if matches!(ran?, Ran::Declined) {
        return Ok(Outcome::Declined);
    }
    step("finish");
    // New audio devices make themselves the default, sometimes seconds later.
    // Without this the user's sound would vanish into the cable.
    let mut found = false;
    for _ in 0..16 {
        std::thread::sleep(Duration::from_millis(500));
        found = found || devices::list().is_ok_and(|l| l.cable.is_some());
        let _ = before.restore();
    }
    Ok(if found { Outcome::Installed } else { Outcome::Restart })
}

#[cfg(test)]
mod tests {
    /// Uses the internet: cargo test -- --ignored driver
    #[test]
    #[ignore]
    fn the_driver_package_is_genuine() {
        let dir = std::env::temp_dir().join(format!("vv-driver-{}", crate::store::new_id()));
        let steps = std::cell::RefCell::new(Vec::new());
        let r = super::fetch(&dir, &|s: &str| steps.borrow_mut().push(s.to_string()));
        println!("{r:?} {:?}", steps.borrow());
        assert!(r.is_ok_and(|p| p.exists()));
        // An unsigned file is refused.
        let fake = dir.join("fake.exe");
        std::fs::write(&fake, b"MZ nothing").unwrap();
        assert!(crate::win::signer(&fake).is_err());
        assert!(crate::win::download("http://example.com/", &fake).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
