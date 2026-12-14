# demotool

- Use Rust with Smithay Client Toolkit and the Hyprland global shortcut and lock protocols for Wayland event handling.
- Keep pointer capture in temporary input layers and drawing in pass-through canvas layers so releasing the chord restores mouse interaction immediately.
- Use tiny-skia for antialiased drawing and ksni for the native Omarchy tray menu. The Wayland loop owns drawing and preferences.
