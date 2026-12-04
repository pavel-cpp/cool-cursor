<img src="assets/icon.png" width="96" alt="">

# Cursor Trail

A glowing trail behind the text caret, system-wide on Windows. A Rust port of the
[Smooth Caret Trail](https://github.com/glycin/cool-cursor) IntelliJ plugin by glycin.

[Русская версия](README.ru.md)

## Install

Download from [Releases](https://github.com/pavel-cpp/cool-cursor/releases/latest):

- `cursor-trail-setup-*.exe`: per-user installer, no administrator rights needed. It can start
  Cursor Trail when you sign in.
- `cursor-trail-*-x64.exe`: portable, just run it.

The binaries are not code-signed, so Windows SmartScreen may warn on first launch.

## Usage

Cursor Trail lives in the tray. The menu (currently in Russian only) toggles the effect and sets
the trail shape (straight, curve, sine, random), number of lines (1–3), thickness, head, tail and
glow colors, and autostart. It also shows which source last reported the caret.

All settings are stored in `%APPDATA%\CursorTrail\config.ini`, including the two that have no
menu entry: `duration_ms` and `ease`. The file is re-read on the next caret move.

## Compatibility

The caret position is taken from MSAA, the Win32 system caret or UI Automation, whichever answers
first. Applications that report the caret through none of them get no trail.

Tested so far: a classic Win32 text box, and parts of Firefox. Other applications may have quirks.

- Read-only text, such as a web page, is ignored on purpose.
- Windows running as administrator may require running Cursor Trail with the same rights.
- The overlay is not visible in exclusive fullscreen.
- UI Automation switches some applications (browsers, for example) into accessibility mode, which
  may add to their load.

To see what each source reports for the focused application, run the probe and reproduce the
problem within 30 seconds (it does not read typed text):

```
cargo run --release --example probe -- 30
```

## Build

Requires Rust with the MSVC toolchain, and [Inno Setup](https://jrsoftware.org/isinfo.php) for the
installer.

```
cargo test
cargo build --release
"C:\Program Files\Inno Setup 7\ISCC.exe" installer\cursor-trail.iss
```

The installer is written to `dist\`. `cargo run --example make_icon` regenerates the icon.

## License

[GPL-3.0](LICENSE). Ported from Smooth Caret Trail, © 2026 glycin, used under the
[MIT license](LICENSE-MIT-glycin).
