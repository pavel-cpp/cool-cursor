//! Diagnostics: `cargo run --example probe -- 20` prints, for 20 seconds, what every caret
//! source reports for the focused app. No typed text is read.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayGetUBound};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

#[allow(dead_code)]
#[path = "../src/caret.rs"]
mod caret;

fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    // SAFETY: read-only diagnostics; buffers are correctly sized.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
        let start = Instant::now();
        let mut last = String::new();
        while start.elapsed() < Duration::from_secs(seconds) {
            std::thread::sleep(Duration::from_millis(100));
            let picked = caret::sample(Some(&uia));
            let line = format!("{}\n    => app uses {picked:?}", report(&uia));
            if line != last {
                println!("[{:5.1}] {line}", start.elapsed().as_secs_f32());
                last = line;
            }
        }
    }
}

unsafe fn report(uia: &IUIAutomation) -> String {
    unsafe {
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(0, &mut gui);
        let focus = if gui.hwndFocus.is_invalid() { GetForegroundWindow() } else { gui.hwndFocus };
        let mut class = [0u16; 128];
        let n = GetClassNameW(focus, &mut class) as usize;
        let mut out = format!("class={}", String::from_utf16_lossy(&class[..n]));

        let mut raw = std::ptr::null_mut();
        if AccessibleObjectFromWindow(focus, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).is_ok() && !raw.is_null() {
            let object = IAccessible::from_raw(raw);
            let me = VARIANT::from(CHILDID_SELF as i32);
            let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
            let located = object.accLocation(&mut x, &mut y, &mut w, &mut h, &me).is_ok();
            let state = object.get_accState(&me).ok().and_then(|v| i32::try_from(&v).ok());
            out += &format!("\n    msaa ok={located} x={x} y={y} w={w} h={h} state={state:x?}");
        }

        if !gui.hwndCaret.is_invalid() {
            let mut p = POINT { x: gui.rcCaret.left, y: gui.rcCaret.top };
            let _ = ClientToScreen(gui.hwndCaret, &mut p);
            out += &format!("\n    win32 x={} y={} h={}", p.x, p.y, gui.rcCaret.bottom - gui.rcCaret.top);
        }

        let Ok(element) = uia.GetFocusedElement() else { return out };
        let kind = element.CurrentControlType().map_or(0, |t| t.0);
        let value_read_only = element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|v| v.CurrentIsReadOnly())
            .map(|b| b.as_bool())
            .ok();
        out += &format!("\n    uia type={kind} class={:?} valueReadOnly={value_read_only:?}", element.CurrentClassName().ok());
        let mut range = None;
        if let Ok(p) = element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            let mut active = Default::default();
            if let Ok(r) = p.GetCaretRange(&mut active) {
                out += &format!(" caretRange active={}", active.as_bool());
                range = Some(r);
            }
        } else if let Ok(p) = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
            range = p.GetSelection().and_then(|s| s.GetElement(0)).ok();
            out += " selection";
        }
        if let Some(range) = range {
            let read_only = range.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok().and_then(|v| bool::try_from(&v).ok());
            out += &format!(" textReadOnly={read_only:?} rect={:?}", rect(&range));
            if let Ok(wider) = range.Clone() {
                let _ = wider.ExpandToEnclosingUnit(TextUnit_Character);
                out += &format!(" charRect={:?}", rect(&wider));
            }
        }
        out
    }
}

unsafe fn rect(range: &IUIAutomationTextRange) -> Option<[i32; 4]> {
    unsafe {
        let array = range.GetBoundingRectangles().ok()?;
        let mut data = std::ptr::null_mut();
        if !SafeArrayGetUBound(array, 1).is_ok_and(|last| last >= 3) || SafeArrayAccessData(array, &mut data).is_err() {
            return None;
        }
        let v = std::slice::from_raw_parts(data as *const f64, 4);
        Some([v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32])
    }
}
