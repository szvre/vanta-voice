//! Small messages over whatever is on the screen, so a shortcut pressed inside
//! a game gets an answer. The window never takes the focus or a click, and its
//! thread sleeps while nothing is shown.
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Once};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Replay,
    Record,
    Pause,
    Done,
    Sound,
    Voice,
    Mic,
    Muted,
    Off,
    Error,
}
impl Icon {
    /// Symbols from the icon font that is part of Windows
    fn glyph(self) -> u16 {
        match self {
            Self::Replay => 0xE81C,
            Self::Record => 0xE7C8,
            Self::Pause => 0xE769,
            Self::Done => 0xE73E,
            Self::Sound => 0xE8D6,
            Self::Voice => 0xE9E9,
            Self::Mic => 0xE720,
            Self::Muted => 0xE74F,
            Self::Off => 0xE7E8,
            Self::Error => 0xE7BA,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub icon: Icon,
    pub title: String,
    pub detail: String,
    /// Background, text and accent as 0xRRGGBB
    pub colours: [u32; 3],
    pub fade: bool,
}

#[derive(Default)]
struct Box2 {
    next: Mutex<Option<Note>>,
    hwnd: AtomicIsize,
}

#[derive(Default)]
pub struct Overlay {
    b: Arc<Box2>,
    started: std::cell::OnceCell<()>,
}

const NEW: u32 = WM_APP + 1;
const HOLD_MS: u32 = 2600;
const FULL: u8 = 248;

impl Overlay {
    pub fn show(&self, n: Note) {
        *self.b.next.lock().unwrap_or_else(|e| e.into_inner()) = Some(n);
        self.started.get_or_init(|| {
            let b = self.b.clone();
            let _ = std::thread::Builder::new().name("vv-note".into()).spawn(move || unsafe { run(b) });
        });
        let h = self.b.hwnd.load(Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as _)), NEW, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct Ctx {
    b: Arc<Box2>,
    note: Option<Note>,
    alpha: f32,
    leaving: bool,
    dpi: u32,
}

unsafe fn run(b: Arc<Box2>) {
    static CLASS: Once = Once::new();
    let Ok(module) = GetModuleHandleW(None) else { return };
    CLASS.call_once(|| {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("VantaVoiceNote"), ..Default::default() };
        RegisterClassW(&wc);
    });
    let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let Ok(hwnd) = CreateWindowExW(ex, w!("VantaVoiceNote"), w!("Vanta Voice message"), WS_POPUP, 0, 0, 10, 10, None, None, Some(module.into()), None) else { return };
    let round = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
    let ctx = Box::into_raw(Box::new(Ctx { b: b.clone(), note: None, alpha: 0.0, leaving: false, dpi: 96 }));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx as isize);
    b.hwnd.store(hwnd.0 as isize, Relaxed);
    // The first message was left before the window existed.
    let _ = PostMessageW(Some(hwnd), NEW, WPARAM(0), LPARAM(0));
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        DispatchMessageW(&m);
    }
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    (0..3).fold(0, |o, i| {
        let (x, y) = ((a >> (i * 8)) as u8 as f32, (b >> (i * 8)) as u8 as f32);
        o | ((x + (y - x) * t) as u32) << (i * 8)
    })
}
/// Windows wants blue first.
fn cr(c: u32) -> COLORREF {
    COLORREF((c & 0xff) << 16 | (c & 0xff00) | c >> 16)
}

unsafe fn font(px: i32, weight: i32, name: &str) -> HFONT {
    CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(name))
}

/// Draw the message, or with `measure` only find out how wide its text is.
unsafe fn draw(dc: HDC, c: &Ctx, r: RECT, measure: bool) -> i32 {
    let Some(n) = &c.note else { return 0 };
    let px = |v: i32| v * c.dpi as i32 / 96;
    let [bg, fg, accent] = n.colours;
    let bg = mix(bg, fg, 0.09);
    let (title, detail, icons) = (font(px(15), 600, "Segoe UI Semibold"), font(px(13), 400, "Segoe UI"), font(px(21), 400, "Segoe MDL2 Assets"));
    let text = |f: HFONT, s: &[u16], r: RECT, colour: u32, fmt: DRAW_TEXT_FORMAT| {
        let old = SelectObject(dc, f.into());
        SetTextColor(dc, cr(colour));
        let mut s = s.to_vec();
        let mut r = r;
        if !s.is_empty() {
            DrawTextW(dc, &mut s, &mut r, fmt | DT_SINGLELINE | DT_NOPREFIX);
        }
        SelectObject(dc, old);
        r.right - r.left
    };
    let (t, d): (Vec<u16>, Vec<u16>) = (n.title.encode_utf16().collect(), n.detail.encode_utf16().collect());
    let mut w = 0;
    if measure {
        w = text(title, &t, RECT::default(), fg, DT_CALCRECT).max(text(detail, &d, RECT::default(), fg, DT_CALCRECT));
    } else {
        let b = CreateSolidBrush(cr(bg));
        FillRect(dc, &r, b);
        let _ = DeleteObject(b.into());
        SetBkMode(dc, TRANSPARENT);
        let tint = match n.icon {
            Icon::Record | Icon::Error => 0xFF6B62,
            Icon::Off | Icon::Muted | Icon::Pause => mix(bg, fg, 0.65),
            _ => accent,
        };
        text(icons, &[n.icon.glyph()], RECT { left: 0, top: r.top, right: px(58), bottom: r.bottom }, tint, DT_CENTER | DT_VCENTER);
        let (left, right) = (px(58), r.right - px(20));
        if d.is_empty() {
            text(title, &t, RECT { left, top: r.top, right, bottom: r.bottom - px(1) }, fg, DT_VCENTER | DT_END_ELLIPSIS);
        } else {
            text(title, &t, RECT { left, top: px(12), right, bottom: px(34) }, fg, DT_VCENTER | DT_END_ELLIPSIS);
            text(detail, &d, RECT { left, top: px(33), right, bottom: px(53) }, mix(bg, fg, 0.7), DT_VCENTER | DT_END_ELLIPSIS);
        }
    }
    for f in [title, detail, icons] {
        let _ = DeleteObject(f.into());
    }
    w
}

unsafe fn place(hwnd: HWND, c: &mut Ctx) {
    // The screen the user is looking at, which is the one with the game.
    let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    let (mut dx, mut dy) = (96, 96);
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    c.dpi = dx.max(48);
    let px = |v: i32| v * c.dpi as i32 / 96;
    let dc = GetDC(Some(hwnd));
    let text = draw(dc, c, RECT::default(), true);
    ReleaseDC(Some(hwnd), dc);
    let a = mi.rcWork;
    let w = (text + px(58 + 22)).clamp(px(210), px(440).min(a.right - a.left - px(40)));
    let h = px(if c.note.as_ref().is_some_and(|n| n.detail.is_empty()) { 50 } else { 66 });
    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), a.right - w - px(22), a.top + px(22), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ctx;
    if p.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    let c = &mut *p;
    let alpha = |a: f32| {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a.clamp(0.0, 1.0) * FULL as f32) as u8, LWA_ALPHA);
    };
    match msg {
        NEW => {
            let next = c.b.next.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(n) = next {
                c.leaving = false;
                c.alpha = if n.fade { c.alpha.max(0.05) } else { 1.0 };
                c.note = Some(n);
                alpha(c.alpha);
                place(hwnd, c);
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
                SetTimer(Some(hwnd), 1, if c.alpha < 1.0 { 15 } else { HOLD_MS }, None);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let fade = c.note.as_ref().is_some_and(|n| n.fade);
            if !c.leaving && c.alpha < 1.0 {
                c.alpha = (c.alpha + 0.13).min(1.0);
                if c.alpha >= 1.0 {
                    SetTimer(Some(hwnd), 1, HOLD_MS, None);
                }
            } else {
                if !c.leaving {
                    c.leaving = true;
                    SetTimer(Some(hwnd), 1, 15, None);
                }
                c.alpha = if fade { c.alpha - 0.09 } else { 0.0 };
                if c.alpha <= 0.0 {
                    let _ = KillTimer(Some(hwnd), 1);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    c.alpha = 0.0;
                    c.note = None;
                }
            }
            alpha(c.alpha);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            draw(dc, c, r, false);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
