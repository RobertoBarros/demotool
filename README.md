# demotool

Draw directly on your screen in Omarchy. Hold **Left Option + Q** to point. While holding the shortcut, drag with the **left mouse button** to draw. Release the mouse button to go back to pointing. Release the shortcut to use your apps normally with the strokes still visible.

| Shortcut | Action |
| --- | --- |
| Left Option + Q | Point, or drag with the left mouse button to draw |
| Left Option + S | Undo the last stroke |
| Left Option + the key to the left of 1 | Clear all strokes |

Click the tray icon in the top bar to choose one of eight colors, change the autostart setting, or quit the app. The pointer dot uses the selected brush color. Autostart is enabled by default, and changes take effect the next time you log in. You can also open the app from the launcher.

Each drag is a separate undo step, even if you keep holding Left Option + Q between strokes.

To show your annotations in a call or recording, share the **entire monitor**. The overlay also appears when you project that display. Strokes are discarded when you quit the app.

## Installation

With Rust and Cargo installed, run `./integration/install` from your Omarchy session. The installer builds using the lockfile, installs the app for the current user, configures the shortcuts, and pins the tray icon. It prints the location of the configuration backups. The app uses Hyprland 0.57.2 and the session D-Bus.

Run `cargo test --locked` to check undo history and preferences.
