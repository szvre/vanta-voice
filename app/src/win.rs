//! Small Windows helpers.
use std::path::{Path, PathBuf};
use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn known(id: *const windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}
pub fn music_folder() -> PathBuf {
    known(&FOLDERID_Music).unwrap_or_else(std::env::temp_dir)
}
pub fn data_folder() -> PathBuf {
    match std::env::var_os("VANTA_VOICE_DATA") {
        Some(p) => PathBuf::from(p),
        None => known(&FOLDERID_RoamingAppData).unwrap_or_else(std::env::temp_dir).join("Vanta Voice"),
    }
}

/// Open a web page or folder with the program Windows uses for it.
pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}
pub fn reveal(p: &Path) {
    let _ = std::process::Command::new("explorer.exe").raw_arg_compat(&format!("/select,\"{}\"", p.display())).spawn();
}
trait RawArg {
    fn raw_arg_compat(&mut self, s: &str) -> &mut Self;
}
impl RawArg for std::process::Command {
    fn raw_arg_compat(&mut self, s: &str) -> &mut Self {
        std::os::windows::process::CommandExt::raw_arg(self, s)
    }
}

/// Holds the "already running" marker. A second start only wakes the first.
pub struct Single(#[allow(dead_code)] HANDLE);
/// Ask a running copy to save and close, and wait until it has.
pub fn ask_quit() {
    let tag = if std::env::var_os("VANTA_VOICE_DATA").is_some() { "Test" } else { "" };
    unsafe {
        let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(format!("VantaVoice.Quit{tag}"))) else { return };
        let _ = SetEvent(ev);
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(format!("VantaVoice.Running{tag}"))) {
                Ok(m) => drop(CloseHandle(m)),
                Err(_) => return,
            }
        }
    }
}

pub fn single(on_show: impl Fn(bool) + Send + 'static) -> Option<Single> {
    let tag = if std::env::var_os("VANTA_VOICE_DATA").is_some() { "Test" } else { "" };
    unsafe {
        let m = CreateMutexW(None, false, &HSTRING::from(format!("VantaVoice.Running{tag}"))).ok()?;
        let twice = GetLastError() == ERROR_ALREADY_EXISTS;
        let ev = CreateEventW(None, false, false, &HSTRING::from(format!("VantaVoice.Show{tag}"))).ok()?;
        if twice {
            let _ = SetEvent(ev);
            return None;
        }
        let quit = CreateEventW(None, false, false, &HSTRING::from(format!("VantaVoice.Quit{tag}"))).ok()?;
        let (ev, quit) = (ev.0 as isize, quit.0 as isize);
        let _ = std::thread::Builder::new().name("vv-single".into()).spawn(move || {
            loop {
                match WaitForMultipleObjects(&[HANDLE(ev as _), HANDLE(quit as _)], false, INFINITE).0 {
                    0 => on_show(true),
                    1 => on_show(false),
                    _ => break,
                }
            }
        });
        Some(Single(m))
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn autostart() -> bool {
    use windows::Win32::System::Registry::*;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from("Vanta Voice"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}
pub fn set_autostart(on: bool) -> Result<()> {
    use windows::Win32::System::Registry::*;
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from("Vanta Voice"));
            return Ok(());
        }
        let exe = std::env::current_exe().unwrap_or_default();
        let v: Vec<u16> = format!("\"{}\" --hidden", exe.display()).encode_utf16().chain([0]).collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from("Vanta Voice"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok()
    }
}

/// Paint the title bar in the theme's own colours.
pub fn title_bar(hwnd: isize, bg: &str, fg: &str) {
    use windows::Win32::Graphics::Dwm::*;
    let rgb = |s: &str| u32::from_str_radix(s.trim_start_matches('#').get(0..6).unwrap_or("0c0d12"), 16).unwrap_or(0x0c0d12);
    let (b, f) = (rgb(bg), rgb(fg));
    let cr = |c: u32| ((c & 0xff) << 16) | (c & 0xff00) | (c >> 16);
    let lum = ((b >> 16) & 255) * 3 + ((b >> 8) & 255) * 6 + (b & 255);
    let dark = (lum < 1280) as u32;
    unsafe {
        let h = HWND(hwnd as _);
        for (a, v) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, dark), (DWMWA_CAPTION_COLOR, cr(b)), (DWMWA_BORDER_COLOR, cr(b)), (DWMWA_TEXT_COLOR, cr(f))] {
            let _ = DwmSetWindowAttribute(h, a, &v as *const u32 as _, 4);
        }
    }
}

pub fn local_time() -> [u16; 6] {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
}

/// HTTPS download into a file.
pub fn download(url: &str, to: &Path) -> std::result::Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only secure (https) addresses are allowed.".into());
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_file(to);
    unsafe {
        windows::Win32::System::Com::Urlmon::URLDownloadToFileW(None, &HSTRING::from(url), &HSTRING::from(to), 0, None)
            .map_err(|_| "The download failed. Check your internet connection and try again.".to_string())
    }
}

/// The verified signer of a program, or an error when the signature is not valid.
pub fn signer(path: &Path) -> std::result::Result<String, String> {
    use windows::Win32::Security::Cryptography::*;
    use windows::Win32::Security::WinTrust::*;
    unsafe {
        let p = HSTRING::from(path);
        let mut fi = WINTRUST_FILE_INFO { cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(p.as_ptr()), ..Default::default() };
        let mut d = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut fi },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut act = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let r = WinVerifyTrust(HWND(-1isize as _), &mut act, &mut d as *mut _ as _);
        let mut name = String::new();
        if r == 0 {
            let pd = WTHelperProvDataFromStateData(d.hWVTStateData);
            let s = WTHelperGetProvSignerFromChain(pd, 0, false, 0);
            if !s.is_null() && (*s).csCertChain > 0 {
                let c = (*(*s).pasCertChain).pCert;
                let mut b = [0u16; 256];
                let n = CertGetNameStringW(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut b));
                name = String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]);
            }
        }
        d.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND(-1isize as _), &mut act, &mut d as *mut _ as _);
        if r != 0 {
            return Err("The file's digital signature is not valid.".into());
        }
        Ok(name)
    }
}

pub enum Ran {
    Finished,
    Declined,
}

/// Start an installer with the Windows admin prompt and wait for it to close.
pub fn run_elevated(path: &Path) -> std::result::Result<Ran, String> {
    unsafe {
        let (f, dir) = (HSTRING::from(path), HSTRING::from(path.parent().unwrap_or(path)));
        let mut i = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: windows::core::w!("runas"),
            lpFile: PCWSTR(f.as_ptr()),
            lpDirectory: PCWSTR(dir.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut i) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(Ran::Declined) } else { Err(format!("The installer couldn't start: {}", e.message())) };
        }
        WaitForSingleObject(i.hProcess, INFINITE);
        let _ = CloseHandle(i.hProcess);
        Ok(Ran::Finished)
    }
}

/// Move a file to the Recycle Bin, so a wrong click can be undone.
pub fn recycle(p: &Path) -> std::result::Result<(), String> {
    let from: Vec<u16> = p.to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    match unsafe { SHFileOperationW(&mut op) } {
        0 => Ok(()),
        _ => Err("The file couldn't be deleted. It may be open in another program.".into()),
    }
}

pub fn in_front(hwnd: isize) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize == hwnd && !minimised(hwnd) }
}

pub fn minimised(hwnd: isize) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(hwnd as _)).as_bool() }
}

/// Windows saves power on programs without a visible window by slowing them
/// down, which is exactly when a game is in front and the sound must not stop.
pub fn full_speed() {
    use windows::Win32::System::Threading::*;
    let s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    unsafe {
        let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s as *const _ as _, std::mem::size_of_val(&s) as u32);
    }
}
