#![windows_subsystem = "windows"]
//! Vanta Voice. This process holds the engine, the shortcuts and the tray icon.
//! The interface is a WebView2 window that exists only while it is open: with
//! the window closed, its processes and memory are gone too.
mod driver;
mod hotkeys;
mod ipc;
mod medal;
mod sqlite;
mod overlay;
mod starter;
mod store;
mod update;
mod win;

use hotkeys::{Hotkeys, Press};
use overlay::Icon;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use store::Store;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Icon as WinIcon, Window, WindowBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use vv_engine::{Engine, Health, Notice};
use wry::{DragDropEvent, MemoryUsageLevel, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ICON: &[u8] = include_bytes!("../assets/icon64.rgba");

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/assets.rs"));

pub enum Ev {
    Show,
    Ipc(String),
    Key(Press),
    Notice(Notice),
    Drop(Vec<std::path::PathBuf>),
    Drag(bool),
    Menu(String),
    /// Work that finished on another thread
    Do(Box<dyn FnOnce(&mut App) + Send>),
}

struct Ui {
    // The web view has to go before the window it sits in.
    view: WebView,
    window: Window,
    asleep: bool,
}

struct TrayMenu {
    voice: CheckMenuItem,
    mute: CheckMenuItem,
    replay: MenuItem,
    record: MenuItem,
}

pub struct App {
    pub store: Store,
    pub engine: Arc<Engine>,
    pub proxy: EventLoopProxy<Ev>,
    keys: Hotkeys,
    ui: Option<Ui>,
    web: WebContext,
    tray: Option<TrayIcon>,
    menu: Option<TrayMenu>,
    save_at: Option<Instant>,
    pub quit: bool,
    want_close: bool,
    want_hide: bool,
    pub busy_driver: bool,
    pub taking: Option<ipc::Taking>,
    pub overlay: overlay::Overlay,
    pub listen: ipc::Listen,
    /// The last microphone problem, so that it is only reported once
    mic_problem: String,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--quit") {
        return win::ask_quit();
    }
    let event_loop: EventLoop<Ev> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let p = proxy.clone();
    let Some(_single) = win::single(move |show| {
        let _ = p.send_event(if show { Ev::Show } else { Ev::Menu("quit".into()) });
    }) else {
        return;
    };

    win::full_speed();
    let store = Store::open(win::data_folder());
    let p = proxy.clone();
    let engine = Engine::start(store.settings.audio.clone(), Arc::new(move |n| {
        let _ = p.send_event(Ev::Notice(n));
    }));
    let p = proxy.clone();
    let keys = Hotkeys::start(move |k| {
        let _ = p.send_event(Ev::Key(k));
    });
    let web = WebContext::new(Some(store.dir.join("webview")));
    let hidden = args.iter().any(|a| a == "--hidden") || (store.settings.app.start_hidden && store.settings.app.setup_done);
    let mut app = App { store, engine: Arc::new(engine), proxy: proxy.clone(), keys, ui: None, web, tray: None, menu: None, save_at: None, quit: false,
        want_close: false, want_hide: false, busy_driver: false, taking: None, overlay: Default::default(), listen: Default::default(), mic_problem: String::new() };
    if app.store.settings.added < 1 {
        app.store.settings.added = 2;
        app.store.new_shortcuts();
        app.store.dirty.settings = true;
        app.add_starter();
    } else if app.store.settings.added < 2 {
        // Version 1.1.0 came with generated sounds. Swap them for the real recordings.
        app.store.settings.added = 2;
        app.store.dirty.settings = true;
        app.renew_starter();
    }
    if app.store.settings.added < 3 {
        app.store.settings.added = 3;
        app.store.dirty.settings = true;
        app.store.renew_replay();
    }
    app.keys.set(&app.store.settings.hotkeys);
    if app.store.settings.replay.on {
        app.apply_replay();
    }

    let p = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = p.send_event(Ev::Menu(e.id.0));
    })));
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            let _ = p.send_event(Ev::Show);
        }
    }));

    event_loop.run(move |event, target, flow| {
        match event {
            Event::NewEvents(StartCause::Init) => {
                app.make_tray();
                if !hidden {
                    app.show(target);
                }
            }
            Event::UserEvent(e) => app.event(e, target),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => app.want_close = true,
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => app.remember_size(),
            _ => {}
        }
        app.sleep_when_minimised();
        if std::mem::take(&mut app.want_hide) {
            app.hide();
        }
        if app.want_close {
            app.want_close = false;
            if app.store.settings.app.close_to_tray {
                app.hide();
            } else {
                app.quit = true;
            }
        }
        if app.store.is_dirty() && app.save_at.is_none() {
            app.save_at = Some(Instant::now() + Duration::from_millis(600));
        }
        if app.save_at.is_some_and(|t| t <= Instant::now()) || (app.quit && app.store.is_dirty()) {
            app.save_at = None;
            if let Err(e) = app.store.flush() {
                app.toast("error", &e);
            }
        }
        if app.quit {
            app.hide();
            app.tray = None;
            app.engine.shutdown();
            app.keep_unfinished();
            *flow = ControlFlow::Exit;
            return;
        }
        // Asleep until something happens, except while a save is waiting.
        *flow = app.save_at.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
    });
}

impl App {
    fn event(&mut self, e: Ev, target: &EventLoopWindowTarget<Ev>) {
        match e {
            Ev::Show => self.show(target),
            Ev::Ipc(s) => self.ipc(&s),
            Ev::Key(Press::Down(a)) => self.action(&a, true),
            Ev::Key(Press::Up(a)) => self.action(&a, false),
            Ev::Key(Press::Captured(c)) => self.emit("captured", json!(c)),
            Ev::Notice(Notice::Status) => self.emit_status(),
            Ev::Notice(Notice::Error(m)) => self.problem(&m),
            Ev::Notice(Notice::Source) => {
                self.emit("source", json!(0));
                self.note(Icon::Replay, "That program has closed", "Instant replay hears everything again");
            }
            Ev::Drop(p) => {
                self.emit("drag", json!(false));
                self.add_sounds(p, None);
            }
            Ev::Drag(on) => self.emit("drag", json!(on)),
            Ev::Menu(id) => match id.as_str() {
                "open" => self.show(target),
                "quit" => self.quit = true,
                a => self.action(a, true),
            },
            Ev::Do(f) => f(self),
        }
    }

    /// Close the window but always keep running, whatever the close button does.
    pub fn hide_soon(&mut self) {
        self.want_hide = true;
    }

    fn show(&mut self, target: &EventLoopWindowTarget<Ev>) {
        if let Some(u) = &self.ui {
            u.window.set_minimized(false);
            u.window.set_visible(true);
            u.window.set_focus();
            return;
        }
        let a = &self.store.settings.app;
        let icon = WinIcon::from_rgba(ICON.to_vec(), 64, 64).ok();
        let size = tao::dpi::LogicalSize::new(a.window[0].clamp(980, 6000) as f64, a.window[1].clamp(640, 4000) as f64);
        let window = WindowBuilder::new()
            .with_title("Vanta Voice")
            .with_inner_size(size)
            .with_min_inner_size(tao::dpi::LogicalSize::new(980.0, 640.0))
            .with_window_icon(icon)
            .with_visible(false)
            .build(target);
        let window = match window {
            Ok(w) => w,
            Err(e) => return fatal(&format!("The window couldn't be opened: {e}")),
        };
        win::title_bar(window.hwnd(), &a.background, &a.text);
        let (p, p2) = (self.proxy.clone(), self.proxy.clone());
        // Leave out browser features an audio tool never needs.
        let mut flags = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,AutofillServerCommunication,OptimizationHints \
            --disable-background-networking --disable-component-update --disable-extensions --disable-sync --no-first-run --renderer-process-limit=1"
            .to_string();
        if cfg!(feature = "uitest") {
            if let Ok(port) = std::env::var("VANTA_VOICE_DEBUG") {
                // Draw even while the screen is locked or something covers the window.
                flags = flags.replace("--disable-features=", "--disable-features=CalculateNativeWinOcclusion,");
                flags += &format!(" --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --remote-debugging-port={port}");
            }
        }
        let bg = u32::from_str_radix(a.background.trim_start_matches('#'), 16).unwrap_or(0x0c0d12);
        let view = WebViewBuilder::new_with_web_context(&mut self.web)
            .with_custom_protocol("vv".into(), |_, req| match req.uri().path().strip_prefix("/medal/") {
                Some(n) => picture(n),
                None => asset(req.uri().path()),
            })
            .with_url("http://vv.localhost/index.html")
            // Tests also have to run while the screen is off, when no frame is ever drawn.
            .with_initialization_script(if cfg!(feature = "uitest") { "window.requestAnimationFrame=f=>setTimeout(()=>f(performance.now()),16);window.cancelAnimationFrame=clearTimeout" } else { "" })
            .with_background_color(((bg >> 16) as u8, (bg >> 8) as u8, bg as u8, 255))
            .with_devtools(cfg!(debug_assertions))
            .with_browser_accelerator_keys(cfg!(debug_assertions))
            .with_additional_browser_args(flags)
            .with_ipc_handler(move |r| {
                let _ = p.send_event(Ev::Ipc(r.into_body()));
            })
            .with_drag_drop_handler(move |e| {
                let _ = p2.send_event(match e {
                    DragDropEvent::Enter { .. } => Ev::Drag(true),
                    DragDropEvent::Drop { paths, .. } => Ev::Drop(paths),
                    DragDropEvent::Leave => Ev::Drag(false),
                    _ => return true,
                });
                true
            })
            // Only our own pages load in here, whatever a preset or file name contains.
            .with_navigation_handler(|u| u.starts_with("http://vv.localhost/"))
            .build(&window);
        match view {
            Ok(view) => {
                let _ = view.zoom(a.zoom);
                window.set_visible(true);
                window.set_focus();
                self.ui = Some(Ui { view, window, asleep: false });
            }
            Err(e) => fatal(&format!("Vanta Voice needs the Microsoft Edge WebView2 Runtime to show its window. Windows normally includes it; you can get it from Microsoft.\n\n{e}")),
        }
    }

    /// Close the window completely. The engine does not notice.
    fn hide(&mut self) {
        self.keys.capture(false);
        if let Some(u) = self.ui.take() {
            u.window.set_visible(false);
            drop(u.view);
        }
    }

    /// A minimised web view keeps drawing unless it is told to stop.
    fn sleep_when_minimised(&mut self) {
        if let Some(u) = &mut self.ui {
            let small = win::minimised(u.window.hwnd());
            if small != u.asleep {
                u.asleep = small;
                let _ = u.view.set_visible(!small);
                let _ = u.view.set_memory_usage_level(if small { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal });
            }
        }
    }

    fn remember_size(&mut self) {
        if let Some(u) = &self.ui {
            if !u.window.is_minimized() && !u.window.is_maximized() {
                let s = u.window.inner_size().to_logical::<f64>(u.window.scale_factor());
                let s = [s.width as i32, s.height as i32];
                if s[0] > 400 && s != self.store.settings.app.window {
                    self.store.settings.app.window = s;
                    self.store.dirty.settings = true;
                }
            }
        }
    }

    pub fn restyle(&self) {
        if let Some(u) = &self.ui {
            let a = &self.store.settings.app;
            win::title_bar(u.window.hwnd(), &a.background, &a.text);
            let _ = u.view.zoom(a.zoom);
        }
    }

    pub fn emit(&self, name: &str, data: Value) {
        if let Some(u) = &self.ui {
            let _ = u.view.evaluate_script(&format!("window.__vv&&window.__vv({})", json!([name, data])));
        }
    }

    pub fn toast(&self, kind: &str, text: &str) {
        self.emit("toast", json!({"kind": kind, "text": text}));
    }

    /// Tell the user what a key or button just did: inside the window while it is
    /// in front, otherwise as a small message over the game.
    pub fn note(&self, icon: Icon, title: &str, detail: &str) {
        let front = self.ui.as_ref().is_some_and(|u| win::in_front(u.window.hwnd()));
        let a = &self.store.settings.app;
        if front || !a.popups {
            let kind = if icon == Icon::Error { "error" } else { "ok" };
            return self.emit("toast", json!({"kind": kind, "text": title, "detail": detail}));
        }
        let c = |s: &str, or| u32::from_str_radix(s.trim_start_matches('#').get(0..6).unwrap_or(""), 16).unwrap_or(or);
        self.overlay.show(overlay::Note {
            icon,
            title: title.into(),
            detail: detail.into(),
            colours: [c(&a.background, 0x0a0a0c), c(&a.text, 0xececf1), c(&a.accent, 0x7c8cff)],
            fade: !a.low_power && self.store.settings.ui["motion"] != "none",
        });
    }

    /// Something went wrong that the user should know about now.
    pub fn problem(&self, m: &str) {
        let (a, b) = m.split_once(". ").unwrap_or((m, ""));
        self.note(Icon::Error, a.trim_end_matches('.'), b);
    }

    pub fn hotkeys(&self) -> &Hotkeys {
        &self.keys
    }

    fn make_tray(&mut self) {
        let s = &self.store.settings;
        let voice = CheckMenuItem::with_id("toggleVoice", "Changed voice", true, s.audio.voice_on, None);
        let mute = CheckMenuItem::with_id("mute", "Mute microphone", true, s.audio.muted, None);
        let replay = MenuItem::with_id("saveReplay", "Save instant replay", true, None);
        let record = MenuItem::with_id("record", "Start or stop recording", true, None);
        let m = Menu::new();
        let _ = m.append_items(&[
            &MenuItem::with_id("open", "Open Vanta Voice", true, None),
            &PredefinedMenuItem::separator(),
            &replay,
            &record,
            &MenuItem::with_id("stopSounds", "Stop all sounds", true, None),
            &PredefinedMenuItem::separator(),
            &voice,
            &mute,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("quit", "Quit", true, None),
        ]);
        let icon = tray_icon::Icon::from_rgba(ICON.to_vec(), 64, 64).ok();
        let mut b = TrayIconBuilder::new().with_menu(Box::new(m)).with_menu_on_left_click(false).with_tooltip("Vanta Voice");
        if let Some(i) = icon {
            b = b.with_icon(i);
        }
        self.tray = b.build().ok();
        self.menu = Some(TrayMenu { voice, mute, replay, record });
        self.sync_tray();
    }

    pub fn sync_tray(&self) {
        let s = &self.store.settings;
        if let Some(m) = &self.menu {
            m.voice.set_checked(s.audio.voice_on);
            m.mute.set_checked(s.audio.muted);
            m.replay.set_text(if s.replay.on { format!("Save the last {}", ipc::length(s.replay.seconds)) } else { "Turn on instant replay".into() });
            m.record.set_text(if self.engine.shared.tape.recording.load(std::sync::atomic::Ordering::Relaxed) { "Stop recording" } else { "Start recording" });
        }
        if let Some(t) = &self.tray {
            let changed = s.audio.voice_on && s.audio.voice != Default::default();
            let v = if s.audio.muted { "microphone muted" } else if changed { "changed voice" } else { "your normal voice" };
            let _ = t.set_tooltip(Some(format!("Vanta Voice - {v}")));
        }
    }

    pub fn emit_status(&mut self) {
        let st = self.engine.shared.status.lock().map(|s| s.clone()).unwrap_or_default();
        // Every new attempt fails with the same message; saying it once is enough.
        let bad = if st.mic.health == Health::Error { st.mic.message.clone() } else { String::new() };
        if bad != self.mic_problem && !bad.is_empty() {
            self.toast("error", &bad);
        }
        self.mic_problem = bad;
        self.emit("status", json!(st));
    }
}

fn picture(n: &str) -> Answer {
    let b = medal::image(n);
    wry::http::Response::builder()
        .status(if b.is_some() { 200 } else { 404 })
        .header("Content-Type", "image/jpeg")
        .header("Cache-Control", "no-store")
        .body(std::borrow::Cow::Owned(b.unwrap_or_default()))
        .unwrap_or_default()
}

fn fatal(m: &str) {
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Vanta Voice").set_description(m).show();
}
