# demotool

- Use Rust with Smithay Client Toolkit and the Hyprland global shortcut and lock protocols for Wayland event handling.
- Keep pointer capture in temporary input layers and drawing in pass-through canvas layers so releasing the chord restores mouse interaction immediately.
- Use tiny-skia for antialiased drawing and ksni for the native Omarchy tray menu. The Wayland loop owns drawing and preferences.
- For user-facing app changes, build with `cargo build --release --locked --target-dir target` and update the executable used by the Omarchy launcher at `~/.local/bin/demotool`. Relaunch the installed app, confirm the running process uses the new executable, and verify the changed behavior through its normal entry point before reporting completion. For tray changes, verify the menu published by the running app over D-Bus.
