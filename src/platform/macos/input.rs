use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMachPort, CGPoint, CFRetained, CFRunLoop, CFRunLoopSource, CFString,
    kCFBooleanTrue, kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGDisplayHideCursor, CGDisplayShowCursor, CGEvent, CGEventField, CGEventFlags, CGEventMask,
    CGEventTapCallBack, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
};

pub const KEY_S: i64 = 0x01;
pub const KEY_X: i64 = 0x07;

// Synthetic keystrokes from tablet drivers (e.g. Wacom) release the modifier
// ~1 ms after KeyDown while keeping the main key held until button release.
const SYNTHETIC_MODIFIER_RELEASE_WINDOW: Duration = Duration::from_millis(50);

const MOD_CONTROL: u64 = CGEventFlags::MaskControl.0;
const MOD_FORBIDDEN: u64 =
    CGEventFlags::MaskCommand.0 | CGEventFlags::MaskAlternate.0 | CGEventFlags::MaskShift.0;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const CFDictionary) -> bool;
}

// Private CoreGraphics SPI used by overlay/annotation apps to allow cursor hiding
// without activating the accessory app and stealing focus from the frontmost window.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn _CGSDefaultConnection() -> u32;
    fn CGSSetConnectionProperty(
        cid: u32,
        target_cid: u32,
        key: *const CFString,
        value: *const CFBoolean,
    ) -> i32;
}

pub fn enable_background_cursor() {
    let key = CFString::from_static_str("SetsCursorInBackground");
    unsafe {
        let cid = _CGSDefaultConnection();
        if let Some(value) = kCFBooleanTrue {
            let _ = CGSSetConnectionProperty(
                cid,
                cid,
                CFRetained::as_ptr(&key).as_ptr(),
                value as *const CFBoolean,
            );
        }
    }
}

pub fn is_accessibility_trusted(prompt: bool) -> bool {
    if !prompt {
        return unsafe { AXIsProcessTrusted() };
    }
    let key = CFString::from_static_str("AXTrustedCheckOptionPrompt");
    let Some(value) = (unsafe { kCFBooleanTrue }) else {
        return unsafe { AXIsProcessTrusted() };
    };
    let dict = CFDictionary::from_slices(&[&*key], &[value]);
    unsafe { AXIsProcessTrustedWithOptions(CFRetained::as_ptr(&dict).as_ptr().cast()) }
}

pub fn current_pointer_location() -> Option<CGPoint> {
    let event = CGEvent::new(None)?;
    Some(CGEvent::location(Some(&event)))
}

#[derive(Default)]
pub struct CursorGuard {
    hidden: bool,
}

impl CursorGuard {
    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        if hidden {
            CGDisplayHideCursor(0);
        } else {
            CGDisplayShowCursor(0);
        }
        self.hidden = hidden;
    }
}

impl Drop for CursorGuard {
    fn drop(&mut self) {
        self.set_hidden(false);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputAction {
    None,
    StartDraw,
    StopDraw,
    StartEdit,
    StopEdit,
    ControlReleased,
    MouseButton { pressed: bool, location: CGPoint },
    MouseMove(CGPoint),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputOutcome {
    pub action: InputAction,
    pub consume: bool,
}

impl InputOutcome {
    const PASS: Self = Self {
        action: InputAction::None,
        consume: false,
    };

    const CONSUME: Self = Self {
        action: InputAction::None,
        consume: true,
    };
}

#[derive(Default)]
pub struct InputState {
    control_down: bool,
    draw_key_down: bool,
    edit_key_down: bool,
    suppressed_left_mouse_down: bool,
    draw_started_at: Option<Instant>,
    edit_started_at: Option<Instant>,
}

impl InputState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn only_control(&self, flags: u64) -> bool {
        ((flags & MOD_CONTROL) != 0 || self.control_down) && (flags & MOD_FORBIDDEN) == 0
    }

    fn modifier_release_ends(started_at: Option<Instant>, now: Instant) -> bool {
        started_at.is_some_and(|started| {
            now.saturating_duration_since(started) >= SYNTHETIC_MODIFIER_RELEASE_WINDOW
        })
    }

    pub fn handle_flags_changed(
        &mut self,
        flags: u64,
        now: Instant,
        locked: bool,
    ) -> InputOutcome {
        let was_down = self.control_down;
        let is_down = (flags & MOD_CONTROL) != 0;
        self.control_down = is_down;
        if locked || !was_down || is_down {
            return InputOutcome::PASS;
        }
        let end_draw = Self::modifier_release_ends(self.draw_started_at, now);
        let end_edit = Self::modifier_release_ends(self.edit_started_at, now);
        if end_draw {
            self.draw_started_at = None;
        }
        if end_edit {
            self.edit_started_at = None;
        }
        let action = match (end_draw, end_edit) {
            (true, true) => InputAction::ControlReleased,
            (true, false) => InputAction::StopDraw,
            (false, true) => InputAction::StopEdit,
            (false, false) => InputAction::None,
        };
        InputOutcome {
            action,
            consume: false,
        }
    }

    pub fn handle_key_down(
        &mut self,
        keycode: i64,
        flags: u64,
        now: Instant,
        locked: bool,
    ) -> InputOutcome {
        if keycode == KEY_S {
            if self.draw_key_down {
                return InputOutcome::CONSUME;
            }
            if !locked && self.only_control(flags) {
                self.control_down = true;
                self.draw_key_down = true;
                self.draw_started_at = Some(now);
                return InputOutcome {
                    action: InputAction::StartDraw,
                    consume: true,
                };
            }
            return InputOutcome::PASS;
        }
        if keycode == KEY_X {
            if self.edit_key_down {
                return InputOutcome::CONSUME;
            }
            if !locked && self.only_control(flags) {
                self.control_down = true;
                self.edit_key_down = true;
                self.edit_started_at = Some(now);
                return InputOutcome {
                    action: InputAction::StartEdit,
                    consume: true,
                };
            }
        }
        InputOutcome::PASS
    }

    pub fn handle_key_up(&mut self, keycode: i64, locked: bool) -> InputOutcome {
        if keycode == KEY_S && self.draw_key_down {
            self.draw_key_down = false;
            let active = self.draw_started_at.take().is_some();
            return InputOutcome {
                action: if !locked && active {
                    InputAction::StopDraw
                } else {
                    InputAction::None
                },
                consume: true,
            };
        }
        if keycode == KEY_X && self.edit_key_down {
            self.edit_key_down = false;
            let active = self.edit_started_at.take().is_some();
            return InputOutcome {
                action: if !locked && active {
                    InputAction::StopEdit
                } else {
                    InputAction::None
                },
                consume: true,
            };
        }
        InputOutcome::PASS
    }

    pub fn handle_left_mouse_down(
        &mut self,
        location: CGPoint,
        drawing_active: bool,
    ) -> InputOutcome {
        if drawing_active {
            self.suppressed_left_mouse_down = true;
            InputOutcome {
                action: InputAction::MouseButton {
                    pressed: true,
                    location,
                },
                consume: true,
            }
        } else {
            InputOutcome::PASS
        }
    }

    pub fn handle_left_mouse_up(
        &mut self,
        location: CGPoint,
        drawing_active: bool,
    ) -> InputOutcome {
        if self.suppressed_left_mouse_down {
            self.suppressed_left_mouse_down = false;
            InputOutcome {
                action: if drawing_active {
                    InputAction::MouseButton {
                        pressed: false,
                        location,
                    }
                } else {
                    InputAction::None
                },
                consume: true,
            }
        } else if drawing_active {
            InputOutcome {
                action: InputAction::MouseButton {
                    pressed: false,
                    location,
                },
                consume: true,
            }
        } else {
            InputOutcome::PASS
        }
    }

    pub fn handle_left_mouse_dragged(
        &mut self,
        location: CGPoint,
        drawing_active: bool,
    ) -> InputOutcome {
        if drawing_active {
            InputOutcome {
                action: InputAction::MouseMove(location),
                consume: true,
            }
        } else if self.suppressed_left_mouse_down {
            InputOutcome::CONSUME
        } else {
            InputOutcome::PASS
        }
    }

    pub fn handle_mouse_moved(
        &mut self,
        location: CGPoint,
        drawing_active: bool,
    ) -> InputOutcome {
        if drawing_active {
            InputOutcome {
                action: InputAction::MouseMove(location),
                consume: true,
            }
        } else {
            InputOutcome::PASS
        }
    }

    pub fn handle_other_mouse_button(&self, drawing_active: bool) -> InputOutcome {
        if drawing_active {
            InputOutcome::CONSUME
        } else {
            InputOutcome::PASS
        }
    }
}

pub struct EventTap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
}

impl EventTap {
    pub fn install(callback: CGEventTapCallBack, user_info: *mut c_void) -> Option<Self> {
        let mask: CGEventMask = (1 << CGEventType::KeyDown.0)
            | (1 << CGEventType::KeyUp.0)
            | (1 << CGEventType::FlagsChanged.0)
            | (1 << CGEventType::MouseMoved.0)
            | (1 << CGEventType::LeftMouseDown.0)
            | (1 << CGEventType::LeftMouseUp.0)
            | (1 << CGEventType::LeftMouseDragged.0)
            | (1 << CGEventType::RightMouseDown.0)
            | (1 << CGEventType::RightMouseUp.0)
            | (1 << CGEventType::RightMouseDragged.0)
            | (1 << CGEventType::OtherMouseDown.0)
            | (1 << CGEventType::OtherMouseUp.0)
            | (1 << CGEventType::OtherMouseDragged.0);

        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::Default,
                mask,
                callback,
                user_info,
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        let run_loop = CFRunLoop::main()?;
        unsafe {
            run_loop.add_source(Some(&source), kCFRunLoopCommonModes);
        }
        CGEvent::tap_enable(&port, true);
        Some(Self { port, source })
    }

    pub fn reenable(&self) {
        CGEvent::tap_enable(&self.port, true);
    }
}

impl Drop for EventTap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        if let Some(run_loop) = CFRunLoop::main() {
            unsafe {
                run_loop.remove_source(Some(&self.source), kCFRunLoopCommonModes);
            }
        }
        CFMachPort::invalidate(&self.port);
    }
}

pub fn event_keycode(event: NonNull<CGEvent>) -> i64 {
    CGEvent::integer_value_field(Some(unsafe { event.as_ref() }), CGEventField::KeyboardEventKeycode)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u64 = CGEventFlags::MaskControl.0;

    #[test]
    fn holding_ctrl_s_starts_and_stops_drawing_on_key_release() {
        let mut input = InputState::default();
        let t0 = Instant::now();
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL, t0, false),
            InputOutcome {
                action: InputAction::StartDraw,
                consume: true,
            }
        );
        // Key repeat is consumed without re-triggering StartDraw.
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL, t0 + Duration::from_millis(100), false),
            InputOutcome::CONSUME
        );
        assert_eq!(
            input.handle_key_up(KEY_S, false),
            InputOutcome {
                action: InputAction::StopDraw,
                consume: true,
            }
        );
    }

    #[test]
    fn wacom_synthetic_ctrl_release_keeps_drawing_until_s_key_up() {
        let mut input = InputState::default();
        let t0 = Instant::now();
        // Wacom presses Ctrl, presses S, releases Ctrl ~1ms later, and holds S
        // until the user releases the physical pen button.
        assert_eq!(
            input.handle_flags_changed(CTRL, t0, false),
            InputOutcome::PASS
        );
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL, t0 + Duration::from_millis(1), false),
            InputOutcome {
                action: InputAction::StartDraw,
                consume: true,
            }
        );
        assert_eq!(
            input.handle_flags_changed(0, t0 + Duration::from_millis(2), false),
            InputOutcome::PASS
        );
        // Releasing the pen button later sends KeyUp(S), which stops drawing.
        assert_eq!(
            input.handle_key_up(KEY_S, false),
            InputOutcome {
                action: InputAction::StopDraw,
                consume: true,
            }
        );
    }

    #[test]
    fn other_or_extra_modifiers_do_not_trigger_shortcuts() {
        let mut input = InputState::default();
        let t0 = Instant::now();
        assert_eq!(
            input.handle_key_down(KEY_S, CGEventFlags::MaskCommand.0, t0, false),
            InputOutcome::PASS
        );
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL | CGEventFlags::MaskCommand.0, t0, false),
            InputOutcome::PASS
        );
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL | CGEventFlags::MaskAlternate.0, t0, false),
            InputOutcome::PASS
        );
        assert_eq!(
            input.handle_key_down(KEY_X, CTRL | CGEventFlags::MaskShift.0, t0, false),
            InputOutcome::PASS
        );
    }

    #[test]
    fn releasing_control_after_hold_ends_chord_and_consumes_later_key_up() {
        let mut input = InputState::default();
        let t0 = Instant::now();
        assert_eq!(
            input.handle_flags_changed(CTRL, t0, false),
            InputOutcome::PASS
        );
        assert_eq!(
            input.handle_key_down(KEY_S, CTRL, t0, false).action,
            InputAction::StartDraw
        );
        assert_eq!(
            input.handle_flags_changed(0, t0 + Duration::from_millis(100), false),
            InputOutcome {
                action: InputAction::StopDraw,
                consume: false,
            }
        );
        // Releasing S after releasing Control still consumes the matching KeyUp.
        assert_eq!(input.handle_key_up(KEY_S, false), InputOutcome::CONSUME);
    }

    #[test]
    fn ctrl_x_starts_and_stops_edit_shortcut() {
        let mut input = InputState::default();
        let t0 = Instant::now();
        assert_eq!(
            input.handle_key_down(KEY_X, CTRL, t0, false),
            InputOutcome {
                action: InputAction::StartEdit,
                consume: true,
            }
        );
        assert_eq!(
            input.handle_key_down(KEY_X, CTRL, t0 + Duration::from_millis(50), false),
            InputOutcome::CONSUME
        );
        assert_eq!(
            input.handle_key_up(KEY_X, false),
            InputOutcome {
                action: InputAction::StopEdit,
                consume: true,
            }
        );
    }

    #[test]
    fn mouse_up_after_chord_release_is_still_suppressed_to_avoid_stray_clicks() {
        let mut input = InputState::default();
        let p = CGPoint::new(100.0, 200.0);
        assert_eq!(
            input.handle_left_mouse_down(p, true),
            InputOutcome {
                action: InputAction::MouseButton {
                    pressed: true,
                    location: p,
                },
                consume: true,
            }
        );
        // Chord released while mouse button is still held down.
        assert_eq!(
            input.handle_left_mouse_dragged(p, false),
            InputOutcome::CONSUME
        );
        assert_eq!(
            input.handle_left_mouse_up(p, false),
            InputOutcome::CONSUME
        );
        // Subsequent normal click passes through untouched.
        assert_eq!(input.handle_left_mouse_down(p, false), InputOutcome::PASS);
    }
}
