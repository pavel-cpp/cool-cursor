#![windows_subsystem = "windows"]

mod caret;
mod config;
mod overlay;
mod trail;
mod tray;

use caret::{Caret, Source, Tracker};
use config::Config;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};
use trail::Dash;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

const WM_APP_CARET: u32 = WM_APP + 1;
pub const WM_APP_TRAY: u32 = WM_APP + 2;
const TIMER_FRAME: usize = 1;
const SCROLL_QUIET: Duration = Duration::from_millis(250);

pub struct App {
    pub config: Config,
    config_stamp: Option<SystemTime>,
    pub source: Option<Source>,
    overlay: HWND,
    samples: Receiver<Caret>,
    tracker: Tracker,
    dash: Option<(Dash, Instant)>,
    last_wheel: Option<Instant>,
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Never call anything that pumps messages from inside `f`.
pub fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    pub fn reload_config(&mut self) {
        let path = Config::path();
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if stamp != self.config_stamp {
            // A half-saved or locked file keeps the current settings and is retried next time.
            if let Ok(text) = std::fs::read_to_string(path) {
                self.config = Config::parse(&text);
                self.config_stamp = stamp;
            }
        }
    }

    fn on_caret(&mut self, control: HWND) {
        while let Ok(now) = self.samples.try_recv() {
            self.source = Some(now.source);
            let scrolling = self.last_wheel.is_some_and(|t| t.elapsed() < SCROLL_QUIET);
            let Some(prev) = self.tracker.update(now, scrolling) else { continue };
            self.reload_config();
            if !self.config.enabled {
                continue;
            }
            let center = |c: Caret| (c.x as f32, c.y as f32 + c.height as f32 / 2.0);
            let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() / 100);
            let dash = Dash::new(
                center(prev),
                center(now),
                now.height as f32,
                scale_at(now.x, now.y),
                self.config.shape,
                seed,
            );
            self.dash = Some((dash, Instant::now()));
            // SAFETY: `control` is our live window.
            unsafe { SetTimer(Some(control), TIMER_FRAME, 10, None) };
        }
    }

    fn on_frame(&mut self, control: HWND) {
        let Some((dash, started)) = &self.dash else { return };
        let elapsed = started.elapsed().as_secs_f32() * 1000.0;
        if elapsed >= Dash::duration_ms(&self.config) {
            self.dash = None;
            overlay::hide(self.overlay);
            // SAFETY: `control` is our live window.
            unsafe {
                let _ = KillTimer(Some(control), TIMER_FRAME);
            }
            return;
        }
        match dash.render(&self.config, elapsed) {
            Some(frame) => overlay::show(self.overlay, &frame),
            None => overlay::hide(self.overlay),
        }
    }
}

fn scale_at(x: i32, y: i32) -> f32 {
    let (mut dx, mut dy) = (96, 96);
    // SAFETY: out-parameters are valid; on failure they keep 96.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    dx as f32 / 96.0
}

fn is_wheel(lparam: LPARAM) -> bool {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: the buffer is a RAWINPUT and `size` says so; `mouse` is read only for mouse input.
    unsafe {
        let read = GetRawInputData(
            HRAWINPUT(lparam.0 as _),
            RID_INPUT,
            Some(&mut input as *mut _ as *mut _),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        const WHEEL: u16 = (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) as u16;
        read != u32::MAX
            && input.header.dwType == RIM_TYPEMOUSE.0
            && input.data.mouse.Anonymous.Anonymous.usButtonFlags & WHEEL != 0
    }
}

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_CARET => {
            with_app(|app| app.on_caret(hwnd));
        }
        WM_TIMER if wparam.0 == TIMER_FRAME => {
            with_app(|app| app.on_frame(hwnd));
        }
        WM_INPUT => {
            if is_wheel(lparam) {
                with_app(|app| app.last_wheel = Some(Instant::now()));
            }
            // Raw input requires default processing for cleanup.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_APP_TRAY => {
            if matches!(lparam.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) {
                tray::menu(hwnd);
            }
        }
        WM_CLOSE => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        WM_DESTROY => {
            tray::remove(hwnd);
            unsafe { PostQuitMessage(0) };
        }
        _ => {
            // Explorer restarted: the tray is empty again.
            if with_app(|app| app.taskbar_created) == Some(msg) {
                tray::add(hwnd);
            }
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    // SAFETY: standard single-threaded Win32 start-up; every handle used is checked by `?`.
    unsafe {
        // The installer waits on this mutex name too.
        let _mutex = CreateMutexW(None, false, w!("CursorTrail.SingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("CursorTrail.Control");
        let wc = WNDCLASSW { lpfnWndProc: Some(control_proc), hInstance: instance, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        // A hidden top-level window (not message-only) so it receives the TaskbarCreated broadcast.
        let control = CreateWindowExW(
            WINDOW_EX_STYLE(0), class, w!("Cursor Trail"), WS_OVERLAPPED,
            0, 0, 0, 0, None, None, Some(instance), None,
        )?;

        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: control };
        // Without it the only loss is that wheel scrolling may leave trails.
        let _ = RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32);

        let (tx, samples) = channel();
        if !Config::path().exists() {
            Config::default().save();
        }
        let mut app = App {
            config: Config::default(),
            config_stamp: None,
            source: None,
            overlay: overlay::create(instance)?,
            samples,
            tracker: Tracker::default(),
            dash: None,
            last_wheel: None,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        app.reload_config();
        APP.with(|a| *a.borrow_mut() = Some(app));

        tray::add(control);
        let notify = control.0 as isize;
        std::thread::spawn(move || caret::watch(tx, notify, WM_APP_CARET));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
