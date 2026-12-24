//! Global shortcuts through Raw Input. Unlike a keyboard hook this never sits
//! between the keyboard and a game, adds no input delay, and also reports when
//! a key is released, which push-to-talk needs. Keys still reach the game.
use crate::store::Combo;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Press {
    Down(String),
    Up(String),
    Captured(Combo),
}

type Sink = Box<dyn Fn(Press) + Send>;

#[derive(Default)]
struct Table {
    map: HashMap<Combo, Vec<String>>,
}

pub struct Hotkeys {
    table: Arc<Mutex<Table>>,
    capture: Arc<AtomicBool>,
    hwnd: Arc<AtomicIsize>,
}

struct Ctx {
    table: Arc<Mutex<Table>>,
    capture: Arc<AtomicBool>,
    sink: Sink,
    down: HashSet<u16>,
    held: HashMap<u16, Vec<String>>,
    /// When Ctrl, Shift, Alt and Win were last let go
    freed: HashMap<u16, Instant>,
}

const RECONFIG: u32 = WM_APP + 1;
const fn is_mod(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}
const fn is_mouse(vk: u16) -> bool {
    vk < 7
}

impl Hotkeys {
    pub fn start(sink: impl Fn(Press) + Send + 'static) -> Self {
        let table = Arc::new(Mutex::new(Table::default()));
        let capture = Arc::new(AtomicBool::new(false));
        let hwnd = Arc::new(AtomicIsize::new(0));
        let ctx = Ctx { table: table.clone(), capture: capture.clone(), sink: Box::new(sink), down: HashSet::new(), held: HashMap::new(), freed: HashMap::new() };
        let h = hwnd.clone();
        let _ = std::thread::Builder::new().name("vv-keys".into()).spawn(move || unsafe { run(ctx, h) });
        Self { table, capture, hwnd }
    }

    pub fn set(&self, keys: &BTreeMap<String, Combo>) {
        let mut t = self.table.lock().unwrap_or_else(|e| e.into_inner());
        t.map.clear();
        for (a, c) in keys {
            t.map.entry(c.clone()).or_default().push(a.clone());
        }
        drop(t);
        self.poke();
    }

    /// The next key press is reported instead of acted on.
    pub fn capture(&self, on: bool) {
        self.capture.store(on, Relaxed);
        self.poke();
    }

    fn poke(&self) {
        let h = self.hwnd.load(Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as _)), RECONFIG, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn register(hwnd: HWND, ctx: &Ctx) {
    let mouse = ctx.capture.load(Relaxed) || ctx.table.lock().is_ok_and(|t| t.map.keys().any(|c| is_mouse(c.vk)));
    let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    let kb = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
    let _ = RegisterRawInputDevices(&[kb], size);
    // Mice report up to 8000 times a second, so only listen when a mouse button is used.
    let ms = if mouse {
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd }
    } else {
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_REMOVE, hwndTarget: HWND::default() }
    };
    let _ = RegisterRawInputDevices(&[ms], size);
}

unsafe fn run(ctx: Ctx, out: Arc<AtomicIsize>) {
    let Ok(module) = GetModuleHandleW(None) else { return };
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("VantaVoiceKeys"), ..Default::default() };
    RegisterClassW(&wc);
    let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("VantaVoiceKeys"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None) else { return };
    let ctx = Box::into_raw(Box::new(ctx));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx as isize);
    register(hwnd, &*ctx);
    out.store(hwnd.0 as isize, Relaxed);
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        DispatchMessageW(&m);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ctx = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ctx;
    if !ctx.is_null() {
        match msg {
            RECONFIG => register(hwnd, &*ctx),
            WM_INPUT => {
                let mut raw = RAWINPUT::default();
                let mut n = std::mem::size_of::<RAWINPUT>() as u32;
                let got = GetRawInputData(HRAWINPUT(l.0 as _), RID_INPUT, Some(&mut raw as *mut _ as _), &mut n, std::mem::size_of::<RAWINPUTHEADER>() as u32);
                if got != u32::MAX && got > 0 {
                    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                        let k = raw.data.keyboard;
                        if k.VKey != 255 && k.VKey != 0 {
                            (*ctx).key(k.VKey, k.Flags & 1 == 0);
                        }
                    } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                        let f = raw.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
                        for (down, up, vk) in [(0x10u32, 0x20u32, 4u16), (0x40, 0x80, 0)] {
                            // The two side buttons share one flag and are told apart by the data field.
                            let vk = if vk == 0 { 4 + raw.data.mouse.Anonymous.Anonymous.usButtonData } else { vk };
                            if f & down != 0 {
                                (*ctx).key(vk, true);
                            }
                            if f & up != 0 {
                                (*ctx).key(vk, false);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

/// The combination as people know it, for messages.
pub fn name(c: &Combo) -> String {
    let k = match c.vk {
        0x30..=0x5A => (c.vk as u8 as char).to_string(),
        0x60..=0x69 => format!("Num {}", c.vk - 0x60),
        0x70..=0x87 => format!("F{}", c.vk - 0x6F),
        4 => "Middle mouse".into(),
        5 | 6 => format!("Mouse {}", c.vk - 1),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x14 => "Caps Lock".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        _ => "your key".into(),
    };
    let m = [(1, "Ctrl + "), (2, "Shift + "), (4, "Alt + "), (8, "Win + ")];
    m.iter().filter(|(b, _)| c.mods & b != 0).map(|(_, n)| *n).collect::<String>() + &k
}

fn mods() -> u8 {
    let d = |vk: i32| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
    d(0x11) as u8 | (d(0x10) as u8) << 1 | (d(0x12) as u8) << 2 | ((d(0x5B) || d(0x5C)) as u8) << 3
}

/// Whether another program has reserved this combination, as NVIDIA's overlay
/// does with Ctrl + Alt + R. Reserving it for a moment is the only way to ask.
pub fn taken(c: &Combo) -> bool {
    if is_mouse(c.vk) || is_mod(c.vk) {
        return false;
    }
    let m = HOT_KEY_MODIFIERS([(1, 2), (2, 4), (4, 1), (8, 8)].iter().filter(|(b, _)| c.mods & b != 0).map(|(_, w)| w).sum());
    unsafe {
        match RegisterHotKey(None, 0x5656, m, c.vk as u32) {
            Ok(_) => {
                let _ = UnregisterHotKey(None, 0x5656);
                false
            }
            Err(e) => e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult(),
        }
    }
}

/// The wanted combination that fits a key whose press never arrived.
fn swallowed(wanted: impl Iterator<Item = Combo>, vk: u16, mods: u8, taken: impl Fn(&Combo) -> bool) -> Option<Combo> {
    wanted.filter(|c| c.vk == vk && c.mods & !mods == 0).filter(|c| taken(c)).max_by_key(|c| c.mods.count_ones())
}

impl Ctx {
    /// Ctrl, Shift, Alt and Win that are held, or were let go a moment ago:
    /// people release a combination in any order.
    fn recent_mods(&self) -> u8 {
        let on = |l: &[u16]| l.iter().any(|v| self.down.contains(v) || self.freed.get(v).is_some_and(|t| t.elapsed() < Duration::from_millis(700)));
        on(&[0x11, 0xA2, 0xA3]) as u8 | (on(&[0x10, 0xA0, 0xA1]) as u8) << 1 | (on(&[0x12, 0xA4, 0xA5]) as u8) << 2 | (on(&[0x5B, 0x5C]) as u8) << 3
    }

    /// When another program has reserved a combination, Windows hides the press
    /// from everyone else and only the release arrives. Act on that instead.
    fn released_only(&mut self, vk: u16) {
        let m = self.recent_mods();
        if self.capture.load(Relaxed) {
            let c = Combo { mods: m, vk };
            if taken(&c) {
                self.capture.store(false, Relaxed);
                (self.sink)(Press::Captured(c));
            }
            return;
        }
        let hit = {
            let t = self.table.lock().unwrap_or_else(|e| e.into_inner());
            swallowed(t.map.keys().cloned(), vk, m, taken).and_then(|c| t.map.get(&c).cloned())
        };
        for a in hit.unwrap_or_default().into_iter().filter(|a| a != "talk") {
            (self.sink)(Press::Down(a.clone()));
            (self.sink)(Press::Up(a));
        }
    }

    fn key(&mut self, vk: u16, down: bool) {
        if !down {
            if is_mod(vk) {
                self.freed.insert(vk, Instant::now());
            }
            if !self.down.remove(&vk) && !is_mod(vk) && !is_mouse(vk) {
                self.released_only(vk);
            }
            for a in self.held.remove(&vk).unwrap_or_default() {
                (self.sink)(Press::Up(a));
            }
            return;
        }
        // The release of a modifier is missed while a window of an administrator is in front.
        if !is_mod(vk) {
            let now = mods();
            let gone = |v: &u16| match v {
                0x11 | 0xA2 | 0xA3 => now & 1 == 0,
                0x10 | 0xA0 | 0xA1 => now & 2 == 0,
                0x12 | 0xA4 | 0xA5 => now & 4 == 0,
                0x5B | 0x5C => now & 8 == 0,
                _ => false,
            };
            self.down.retain(|v| !gone(v));
        }
        // Holding a key repeats it; only the first press counts.
        if !self.down.insert(vk) {
            return;
        }
        if self.capture.load(Relaxed) {
            if !is_mod(vk) {
                self.capture.store(false, Relaxed);
                (self.sink)(Press::Captured(Combo { mods: mods(), vk }));
            }
            return;
        }
        let m = if is_mod(vk) { 0 } else { mods() };
        let hit = {
            let t = self.table.lock().unwrap_or_else(|e| e.into_inner());
            let exact = t.map.get(&Combo { mods: m, vk }).cloned();
            // A key on its own also works while Shift or Ctrl is held, for example
            // to sprint or sneak in a game.
            exact.or_else(|| t.map.get(&Combo { mods: 0, vk }).cloned())
        };
        for a in hit.unwrap_or_default() {
            self.held.entry(vk).or_default().push(a.clone());
            (self.sink)(Press::Down(a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reserved_key_is_found_by_its_release() {
        let c = |mods, vk| Combo { mods, vk };
        let l = || [c(5, 0x52), c(5, 0x4D), c(0, 0x52)].into_iter();
        // Ctrl + Alt + R, reserved by another program
        assert_eq!(swallowed(l(), 0x52, 5, |x| x.mods == 5), Some(c(5, 0x52)));
        // Alt + R belongs to the other program and is not ours
        assert_eq!(swallowed(l(), 0x52, 4, |x| x.mods == 5), None);
        // A release without a press means nothing while the key is free
        assert_eq!(swallowed(l(), 0x52, 5, |_| false), None);
    }

    #[test]
    fn keys_have_names() {
        assert_eq!(name(&Combo { mods: 5, vk: 0x52 }), "Ctrl + Alt + R");
        assert_eq!(name(&Combo { mods: 0, vk: 0x77 }), "F8");
        assert_eq!(name(&Combo { mods: 0, vk: 5 }), "Mouse 4");
    }
}
