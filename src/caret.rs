//! Finding the text caret of whatever application has focus.
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Msaa,
    Win32,
    Uia,
}

/// Caret box in physical screen pixels, plus what identifies the surface it lives on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Caret {
    pub x: i32,
    pub y: i32,
    pub height: i32,
    pub window: isize,
    pub origin: (i32, i32),
    pub source: Source,
}

/// Decides which caret changes deserve a trail.
#[derive(Default)]
pub struct Tracker {
    last: Option<Caret>,
}

impl Tracker {
    /// Returns the previous caret if the move from it to `now` should be drawn.
    pub fn update(&mut self, now: Caret, scrolling: bool) -> Option<Caret> {
        let prev = self.last.replace(now)?;
        let same_surface = prev.window == now.window && prev.origin == now.origin && prev.source == now.source;
        let moved = (prev.x - now.x).abs() > 1 || (prev.y - now.y).abs() > 1;
        (same_surface && moved && !scrolling).then_some(prev)
    }
}

/// Polls forever, sending every change and poking `notify` so its message loop wakes up.
pub fn watch(tx: Sender<Caret>, notify: isize, message: u32) {
    // SAFETY: plain COM initialisation for this thread, which lives as long as the process.
    let uia: Option<IUIAutomation> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()
    };
    if let Some(auto) = uia.as_ref().and_then(|a| a.cast::<IUIAutomation2>().ok()) {
        // A hung target must not freeze the trail for the default 20 seconds.
        unsafe {
            let _ = auto.SetConnectionTimeout(500);
            let _ = auto.SetTransactionTimeout(500);
        }
    }
    let mut last = None;
    let mut last_hit = Instant::now();
    loop {
        // ponytail: polling. SetWinEventHook would idle cheaper but covers only the MSAA source.
        let pause = match last {
            _ if idle_ms() > 2000 => 100,
            Some(Caret { source: Source::Uia, .. }) => 30,
            _ if last_hit.elapsed() > Duration::from_secs(1) => 50,
            _ => 10,
        };
        std::thread::sleep(Duration::from_millis(pause));
        let Some(caret) = sample(uia.as_ref()) else { continue };
        last_hit = Instant::now();
        if last == Some(caret) {
            continue;
        }
        last = Some(caret);
        if tx.send(caret).is_err() {
            return;
        }
        // SAFETY: posting to a window handle is safe even if the window is gone.
        unsafe {
            let _ = PostMessageW(Some(HWND(notify as _)), message, WPARAM(0), LPARAM(0));
        }
    }
}

fn idle_ms() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `info` is correctly sized.
    unsafe {
        if GetLastInputInfo(&mut info).as_bool() { GetTickCount().wrapping_sub(info.dwTime) } else { 0 }
    }
}

/// Left, top, height.
type CaretBox = (i32, i32, i32);

pub fn sample(uia: Option<&IUIAutomation>) -> Option<Caret> {
    // SAFETY: read-only queries with correctly sized out-parameters.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return None;
        }
        let mut frame = RECT::default();
        GetWindowRect(foreground, &mut frame).ok()?;
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let has_gui = GetGUIThreadInfo(0, &mut gui).is_ok();
        let focus = if has_gui && !gui.hwndFocus.is_invalid() { gui.hwndFocus } else { foreground };

        let ((x, y, height), source) = msaa(focus)
            .map(|r| (r, Source::Msaa))
            .or_else(|| has_gui.then(|| win32(&gui)).flatten().map(|r| (r, Source::Win32)))
            .or_else(|| uia.and_then(|a| automation(a)).map(|r| (r, Source::Uia)))?;
        // Anything taller is a focus rectangle or garbage, not a caret.
        (4..=300).contains(&height).then_some(Caret {
            x,
            y,
            height,
            window: focus.0 as isize,
            origin: (frame.left, frame.top),
            source,
        })
    }
}

/// The caret as an accessibility object: classic controls, Chromium, Office.
unsafe fn msaa(window: HWND) -> Option<CaretBox> {
    unsafe {
        let mut raw = std::ptr::null_mut();
        AccessibleObjectFromWindow(window, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        if raw.is_null() {
            return None;
        }
        let object = IAccessible::from_raw(raw);
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        object.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(CHILDID_SELF as i32)).ok()?;
        (h > 0 && (x, y) != (0, 0)).then_some((x, y, h))
    }
}

/// The legacy system caret.
unsafe fn win32(gui: &GUITHREADINFO) -> Option<CaretBox> {
    let r = gui.rcCaret;
    if gui.hwndCaret.is_invalid() || r.bottom <= r.top {
        return None;
    }
    let mut p = POINT { x: r.left, y: r.top };
    unsafe { ClientToScreen(gui.hwndCaret, &mut p).as_bool().then_some((p.x, p.y, r.bottom - r.top)) }
}

/// UI Automation text patterns: Windows Terminal, WPF, UWP.
unsafe fn automation(uia: &IUIAutomation) -> Option<CaretBox> {
    unsafe {
        let element = uia.GetFocusedElement().ok()?;
        let range = match element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            Ok(pattern) => {
                let mut active = Default::default();
                pattern.GetCaretRange(&mut active).ok()?
            }
            Err(_) => {
                let pattern = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
                let range = pattern.GetSelection().ok()?.GetElement(0).ok()?;
                // A real selection has no single caret position.
                let (start, end) = (TextPatternRangeEndpoint_Start, TextPatternRangeEndpoint_End);
                if range.CompareEndpoints(start, &range, end).ok()? != 0 {
                    return None;
                }
                range
            }
        };
        // Browsers keep a "caret" wherever static page text was clicked. Nothing can be typed there.
        let read_only = range.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok();
        if read_only.and_then(|v| bool::try_from(&v).ok()) == Some(true) {
            return None;
        }
        first_rect(&range).or_else(|| {
            // An empty range often has no rectangle: measure the character after the caret instead.
            let wider = range.Clone().ok()?;
            wider.ExpandToEnclosingUnit(TextUnit_Character).ok()?;
            first_rect(&wider)
        })
    }
}

unsafe fn first_rect(range: &IUIAutomationTextRange) -> Option<CaretBox> {
    unsafe {
        let array = range.GetBoundingRectangles().ok()?;
        if array.is_null() {
            return None;
        }
        let mut result = None;
        let mut data = std::ptr::null_mut();
        // The array is flat doubles: left, top, width, height per rectangle.
        if SafeArrayGetUBound(array, 1).is_ok_and(|last| last >= 3) && SafeArrayAccessData(array, &mut data).is_ok() {
            let v = std::slice::from_raw_parts(data as *const f64, 4);
            result = Some((v[0] as i32, v[1] as i32, v[3] as i32));
            let _ = SafeArrayUnaccessData(array);
        }
        let _ = SafeArrayDestroy(array);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_moves_on_the_same_surface_make_a_trail() {
        let a = Caret { x: 10, y: 10, height: 20, window: 1, origin: (0, 0), source: Source::Msaa };
        let b = Caret { x: 90, ..a };
        let mut t = Tracker::default();
        assert_eq!(t.update(a, false), None);
        assert_eq!(t.update(b, false), Some(a));
        assert_eq!(t.update(b, false), None);
        assert_eq!(t.update(a, true), None, "wheel scroll");
        assert_eq!(t.update(Caret { window: 2, ..b }, false), None, "focus change");
        assert_eq!(t.update(Caret { window: 2, origin: (5, 5), ..a }, false), None, "window dragged");
    }
}
