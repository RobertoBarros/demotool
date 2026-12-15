# demotool

Draw directly on your screen in Omarchy Linux or macOS. Hold the draw shortcut (**Left Option + Q** on Omarchy, **Ctrl + S** on macOS) to point. While holding the shortcut, drag with the **left mouse button** to draw. Release the mouse button to go back to pointing. Release the shortcut to use your apps normally with the strokes still visible.

| Action | Omarchy Linux | macOS |
| --- | --- | --- |
| Point, or drag with the left mouse button to draw | Left Option + Q | Ctrl + S |
| Undo the last stroke on release | Tap Left Option + ` (key left of 1) | Tap Ctrl + X |
| Clear all strokes | Hold Left Option + ` for half a second | Hold Ctrl + X for half a second |

Click the tray icon in the top bar to choose one of eight colors, set the brush width to 1, 3, 5, 9, or 13 px, change the autostart setting, or quit the app. The pointer dot reflects the selected brush color and width. New strokes use the selected width, which defaults to 5 px. Autostart is enabled by default, and changes take effect the next time you log in. You can also open the app from the launcher.

Each drag is a separate undo step, even if you keep holding the draw shortcut between strokes.

To show your annotations in a call or recording, share the **entire monitor**. The overlay also appears when you project that display. Strokes are discarded when you quit the app.

## Installation

### Omarchy Linux

With Rust and Cargo installed, run `./integration/install` from your Omarchy session. The installer builds using the lockfile, installs the app for the current user, configures the shortcuts, and pins the tray icon. It prints the location of the configuration backups. The app uses Hyprland 0.57.2 and the session D-Bus.

### macOS

With Rust and Cargo installed, run `./integration/install`. The installer builds using the lockfile, installs `~/Applications/demotool.app`, links `~/.local/bin/demotool`, configures the login LaunchAgent, and launches the app.

On first launch, macOS will ask for **Accessibility** permission (`System Settings > Privacy & Security > Accessibility`) so global shortcuts and pointer capture can work across all apps. You can also open that pane from the menu bar item until permission is granted.

Run `cargo test --locked` to check undo history, preferences, and input/overlay behavior.
