//! A click-through, always-on-top layered window resized to fit each frame.
use crate::trail::Frame;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn create(instance: HINSTANCE) -> Result<HWND> {
    let class = w!("CursorTrail.Overlay");
    // SAFETY: class and window creation with static strings and our own window procedure.
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class, w!("Cursor Trail overlay"), WS_POPUP,
            0, 0, 0, 0, None, None, Some(instance), None,
        )
    }
}

pub fn hide(hwnd: HWND) {
    // SAFETY: our window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn show(hwnd: HWND, frame: &Frame) {
    let (w, h) = (frame.pixels.width() as i32, frame.pixels.height() as i32);
    // SAFETY: the DIB is exactly w*h*4 bytes, the same as the pixmap; every GDI object is released.
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        // ponytail: a fresh bitmap per frame; cache one if full-screen jumps ever stutter.
        if let Ok(bitmap) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let data = frame.pixels.data();
            std::ptr::copy_nonoverlapping(data.as_ptr(), bits as *mut u8, data.len());
            let old = SelectObject(memory, bitmap.into());
            let position = POINT { x: frame.x, y: frame.y };
            let size = SIZE { cx: w, cy: h };
            let origin = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let _ = UpdateLayeredWindow(
                hwnd, Some(screen), Some(&position), Some(&size), Some(memory), Some(&origin),
                COLORREF(0), Some(&blend), ULW_ALPHA,
            );
            // Re-assert topmost: other topmost windows (taskbar, menus) may have moved above us.
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
    }
}
