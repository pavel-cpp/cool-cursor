//! Tray icon, its menu, and the autostart registry value.
use crate::config::{Config, Shape};
use crate::{WM_APP_TRAY, with_app};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

// The installer writes and removes the same value.
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE: PCWSTR = w!("CursorTrail");

const ENABLED: usize = 1;
const GLOW: usize = 2;
const HEAD: usize = 3;
const TAIL: usize = 4;
const GLOW_COLOR: usize = 5;
const AUTOSTART: usize = 6;
const OPEN_CONFIG: usize = 7;
const EXIT: usize = 8;
const SHAPE: usize = 100;
const LINES: usize = 200;
const THICKNESS: usize = 300;
const THICKNESSES: [u8; 6] = [2, 3, 4, 6, 8, 12];

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

pub fn add(hwnd: HWND) {
    let mut d = data(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_APP_TRAY;
    for (slot, c) in d.szTip.iter_mut().zip("Cursor Trail".encode_utf16()) {
        *slot = c;
    }
    // SAFETY: icon resource 1 is embedded by build.rs; `d` is fully initialised.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(Into::into);
        let size = GetSystemMetrics(SM_CXSMICON);
        if let Ok(icon) = LoadImageW(instance, PCWSTR(1 as _), IMAGE_ICON, size, size, LR_SHARED) {
            d.hIcon = HICON(icon.0);
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
    }
}

pub fn remove(hwnd: HWND) {
    // SAFETY: removing our own icon.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}

fn autostart_enabled() -> bool {
    // SAFETY: existence check only, no buffers.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

fn set_autostart(on: bool) {
    // SAFETY: the data pointer and byte length describe `value`, including its terminator.
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
            let bytes = (value.len() * 2) as u32;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, REG_SZ.0, Some(value.as_ptr() as _), bytes);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

fn pick_color(owner: HWND, current: u32) -> Option<u32> {
    // COLORREF is 0x00BBGGRR, the config is 0x00RRGGBB.
    let swap = |c: u32| c.swap_bytes() >> 8;
    let mut custom = [COLORREF(0xFFFFFF); 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(swap(current)),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: the struct and the custom colour array outlive the modal call.
    unsafe { ChooseColorW(&mut dialog).as_bool().then(|| swap(dialog.rgbResult.0)) }
}

unsafe fn item(menu: HMENU, id: usize, text: &str, checked: bool) {
    let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
    unsafe {
        let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
    }
}

unsafe fn submenu(parent: HMENU, text: &str, entries: impl Iterator<Item = (usize, String, bool)>) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (id, label, checked) in entries {
            item(menu, id, &label, checked);
        }
        let _ = AppendMenuW(parent, MF_POPUP, menu.0 as usize, &HSTRING::from(text));
    }
}

pub fn menu(hwnd: HWND) {
    let Some((config, source)) = with_app(|app| {
        app.reload_config();
        (app.config.clone(), app.source)
    }) else {
        return;
    };
    // SAFETY: the menu is built, shown and destroyed here; no app state is borrowed meanwhile.
    let choice = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let separator = || {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        };
        item(menu, ENABLED, "Включено", config.enabled);
        separator();
        let shapes = Shape::ALL.iter().enumerate();
        submenu(menu, "Форма", shapes.map(|(i, s)| (SHAPE + i, s.2.to_string(), s.0 == config.shape)));
        let lines = (1..=3).map(|n| (LINES + n, n.to_string(), n == config.lines as usize));
        submenu(menu, "Количество линий", lines);
        let widths = THICKNESSES.iter();
        submenu(menu, "Толщина", widths.map(|&n| (THICKNESS + n as usize, format!("{n} px"), n as f32 == config.thickness)));
        item(menu, HEAD, "Цвет головы…", false);
        item(menu, TAIL, "Цвет хвоста…", false);
        item(menu, GLOW, "Свечение", config.glow);
        item(menu, GLOW_COLOR, "Цвет свечения…", false);
        separator();
        item(menu, AUTOSTART, "Запускать при входе в Windows", autostart_enabled());
        item(menu, OPEN_CONFIG, "Открыть файл настроек", false);
        let status = match source {
            Some(s) => format!("Каретка найдена через: {s:?}"),
            None => "Каретка пока не найдена".to_string(),
        };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(status));
        separator();
        item(menu, EXIT, "Выход", false);

        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without foreground the menu would not close on an outside click.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        choice.0 as usize
    };

    let mut new: Config = config.clone();
    match choice {
        ENABLED => new.enabled = !new.enabled,
        GLOW => new.glow = !new.glow,
        HEAD => new.head = pick_color(hwnd, new.head).unwrap_or(new.head),
        TAIL => new.tail = pick_color(hwnd, new.tail).unwrap_or(new.tail),
        GLOW_COLOR => new.glow_color = pick_color(hwnd, new.glow_color).unwrap_or(new.glow_color),
        AUTOSTART => set_autostart(!autostart_enabled()),
        OPEN_CONFIG => {
            let path = Config::path();
            if !path.exists() {
                config.save();
            }
            let argument = HSTRING::from(format!("\"{}\"", path.display()));
            // SAFETY: static verb and program name, argument outlives the call.
            unsafe { ShellExecuteW(None, w!("open"), w!("notepad.exe"), &argument, None, SW_SHOWNORMAL) };
        }
        // SAFETY: our window; WM_DESTROY removes the icon and quits.
        EXIT => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        SHAPE..LINES => new.shape = Shape::ALL[choice - SHAPE].0,
        LINES..THICKNESS => new.lines = (choice - LINES) as u8,
        THICKNESS.. => new.thickness = (choice - THICKNESS) as f32,
        _ => {}
    }
    if new != config {
        new.save();
        with_app(|app| app.config = new);
    }
}
