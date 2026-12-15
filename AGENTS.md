# demotool

- Keep all OS-agnostic logic (drawing domain, `tiny-skia` rendering and icons, settings TOML persistence, multi-monitor geometry, and `Session` state machine/menu rules) in `src/core/` exposed via `src/lib.rs`, so platform backends cannot leak into core and future OSes (e.g., Windows) only implement a shell under `src/platform/<os>/`.
- Keep OS-specific backends under `src/platform/<os>/` (`omarchy`, `macos`) behind the uniform `src/platform/mod.rs` contract (`help_text`, `config_path`, `run`) and shared `InstanceLock`, and keep OS-specific installers under `integration/<os>/` dispatched by `integration/install`.
- On Linux (Omarchy), use Rust with Smithay Client Toolkit and the Hyprland global shortcut and lock protocols for Wayland event handling.
- On Linux, keep pointer capture in temporary input layers and drawing in pass-through canvas layers so releasing the chord restores mouse interaction immediately.
- On Linux, use ksni for the native Omarchy tray menu. The Wayland loop owns drawing and preferences.
- On macOS, use `objc2` bindings (`AppKit`, `CoreGraphics`, `CoreFoundation`, `QuartzCore`) with non-activating click-through `NSPanel` overlays per display (`CALayer` backed by `tiny-skia` `CGImage`), `CGEventTap` for global shortcut/pointer interception, `NSStatusBar` for the native menu bar item, and `NSDistributedNotificationCenter` / `NSWorkspace` for screen lock handling.
- Use tiny-skia for antialiased drawing on all platforms.
- For user-facing app changes, build with `cargo build --release --locked --target-dir target` and update the installed executable (`~/.local/bin/demotool` on Omarchy, `~/Applications/demotool.app` and `~/.local/bin/demotool` via `./integration/install` on macOS). Relaunch the installed app, confirm the running process uses the new executable, and verify the changed behavior through its normal entry point before reporting completion. For Linux tray changes, verify the menu published by the running app over D-Bus.
