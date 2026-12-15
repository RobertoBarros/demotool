mod input;
mod overlay;
mod tray;

use std::{
    cell::RefCell,
    env,
    ffi::c_void,
    fs::{self, OpenOptions},
    path::PathBuf,
    process::Command as Process,
    ptr::{self, NonNull},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
    NSApplicationDidChangeScreenParametersNotification, NSMenuItem, NSWorkspace,
    NSWorkspaceSessionDidBecomeActiveNotification, NSWorkspaceSessionDidResignActiveNotification,
};
use objc2_core_graphics::{CGEvent, CGEventTapProxy, CGEventType};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObject,
    NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, NSURL,
};

use crate::{
    drawing::{BrushSize, Color, Drawing},
    settings::Settings,
};

use self::{
    input::{
        CursorGuard, EventTap, InputAction, InputState, current_pointer_location,
        enable_background_cursor, event_keycode, is_accessibility_trusted,
    },
    overlay::OverlayManager,
    tray::TrayMenu,
};

const CLEAR_HOLD: Duration = Duration::from_millis(500);
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const ACCESSIBILITY_POLL: f64 = 1.0;

struct AppState {
    settings_path: PathBuf,
    settings: Settings,
    drawing: Drawing,
    input: InputState,
    cursor: CursorGuard,
    overlays: OverlayManager,
    tray: TrayMenu,
    event_tap: Option<EventTap>,
    edit_deadline: Option<Instant>,
    edit_timer: Option<Retained<NSTimer>>,
    render_timer: Option<Retained<NSTimer>>,
    accessibility_timer: Option<Retained<NSTimer>>,
    last_render: Instant,
    locked: bool,
}

impl AppState {
    fn finish_hold(&mut self) -> bool {
        if self.drawing.active() {
            self.drawing.finish();
            self.cursor.set_hidden(false);
            self.overlays.mark_all_dirty();
            true
        } else {
            self.cursor.set_hidden(false);
            false
        }
    }

    fn cancel_edit_timer(&mut self) {
        if let Some(timer) = self.edit_timer.take() {
            timer.invalidate();
        }
    }

    fn finish_edit_hold(&mut self, now: Instant) -> bool {
        self.cancel_edit_timer();
        if let Some(deadline) = self.edit_deadline.take() {
            if now < deadline {
                self.drawing.undo();
            } else {
                self.finish_hold();
                self.drawing.clear();
            }
            self.overlays.mark_all_dirty();
            true
        } else {
            false
        }
    }

    fn apply_settings(&mut self, settings: Settings) -> bool {
        let mut needs_redraw = false;
        if self.settings.brush != settings.brush {
            self.drawing.set_brush(settings.brush);
            self.overlays.mark_all_dirty();
            needs_redraw = true;
        }
        self.settings = settings;
        self.tray.apply_settings(settings);
        needs_redraw
    }

    fn shutdown(&mut self) {
        self.finish_hold();
        self.cancel_edit_timer();
        if let Some(timer) = self.render_timer.take() {
            timer.invalidate();
        }
        if let Some(timer) = self.accessibility_timer.take() {
            timer.invalidate();
        }
        self.event_tap = None;
        self.overlays.flush(&self.drawing, true);
    }
}

struct ControllerIvars {
    startup: RefCell<Option<(PathBuf, Settings)>>,
    state: RefCell<Option<AppState>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ControllerIvars]
    #[name = "DemotoolController"]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSApplicationDelegate for Controller {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn application_did_finish_launching(&self, _notification: &NSNotification) {
            let Some((settings_path, settings)) = self.ivars().startup.borrow_mut().take() else {
                return;
            };
            let mtm = MainThreadMarker::from(self);
            enable_background_cursor();

            let target: &AnyObject = self;
            let controller_ptr = (self as *const Controller as *mut Controller).cast::<c_void>();
            let trusted = is_accessibility_trusted(false);
            let event_tap = if trusted {
                EventTap::install(Some(event_tap_callback), controller_ptr)
            } else {
                let _ = is_accessibility_trusted(true);
                None
            };
            let needs_accessibility = event_tap.is_none();

            let overlays = OverlayManager::new(mtm);
            let tray = TrayMenu::new(mtm, target, settings, needs_accessibility);

            *self.ivars().state.borrow_mut() = Some(AppState {
                settings_path,
                settings,
                drawing: Drawing::default(),
                input: InputState::default(),
                cursor: CursorGuard::default(),
                overlays,
                tray,
                event_tap,
                edit_deadline: None,
                edit_timer: None,
                render_timer: None,
                accessibility_timer: None,
                last_render: Instant::now() - FRAME_INTERVAL,
                locked: false,
            });

            if needs_accessibility {
                if trusted {
                    eprintln!(
                        "demotool: falha ao criar CGEventTap mesmo com Acessibilidade ativa; verifique também Monitoramento de Entrada em Ajustes do Sistema > Privacidade e Segurança."
                    );
                } else {
                    eprintln!(
                        "demotool: conceda permissão de Acessibilidade em Ajustes do Sistema > Privacidade e Segurança > Acessibilidade para ativar os atalhos globais."
                    );
                }
                self.schedule_accessibility_timer();
            }

            let center = NSNotificationCenter::defaultCenter();
            unsafe {
                center.addObserver_selector_name_object(
                    self,
                    sel!(screensChanged:),
                    Some(NSApplicationDidChangeScreenParametersNotification),
                    None,
                );
            }

            let workspace_center = NSWorkspace::sharedWorkspace().notificationCenter();
            unsafe {
                workspace_center.addObserver_selector_name_object(
                    self,
                    sel!(screenLocked:),
                    Some(NSWorkspaceSessionDidResignActiveNotification),
                    None,
                );
                workspace_center.addObserver_selector_name_object(
                    self,
                    sel!(screenUnlocked:),
                    Some(NSWorkspaceSessionDidBecomeActiveNotification),
                    None,
                );
            }

            let dist_center = NSDistributedNotificationCenter::defaultCenter();
            let lock_name = NSString::from_str("com.apple.screenIsLocked");
            let unlock_name = NSString::from_str("com.apple.screenIsUnlocked");
            unsafe {
                dist_center.addObserver_selector_name_object(
                    self,
                    sel!(screenLocked:),
                    Some(&lock_name),
                    None,
                );
                dist_center.addObserver_selector_name_object(
                    self,
                    sel!(screenUnlocked:),
                    Some(&unlock_name),
                    None,
                );
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn application_will_terminate(&self, _notification: &NSNotification) {
            unsafe {
                NSNotificationCenter::defaultCenter().removeObserver(self);
                NSWorkspace::sharedWorkspace()
                    .notificationCenter()
                    .removeObserver(self);
                NSDistributedNotificationCenter::defaultCenter().removeObserver(self);
            }
            if let Ok(mut guard) = self.ivars().state.try_borrow_mut() {
                if let Some(state) = guard.as_mut() {
                    state.shutdown();
                }
            }
        }
    }

    impl Controller {
        #[unsafe(method(selectColor:))]
        fn select_color(&self, sender: &NSMenuItem) {
            let index = sender.tag();
            if let Some(&color) = usize::try_from(index).ok().and_then(|i| Color::ALL.get(i)) {
                self.update_settings(|settings| settings.brush.color = color);
            }
        }

        #[unsafe(method(selectBrushSize:))]
        fn select_brush_size(&self, sender: &NSMenuItem) {
            let index = sender.tag();
            if let Some(&size) = usize::try_from(index)
                .ok()
                .and_then(|i| BrushSize::ALL.get(i))
            {
                self.update_settings(|settings| settings.brush.size = size);
            }
        }

        #[unsafe(method(toggleAutostart:))]
        fn toggle_autostart(&self, _sender: &AnyObject) {
            self.update_settings(|settings| settings.autostart = !settings.autostart);
        }

        #[unsafe(method(openAccessibility:))]
        fn open_accessibility(&self, _sender: &AnyObject) {
            let url_str = NSString::from_str(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            );
            if let Some(url) = NSURL::URLWithString(&url_str) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: &AnyObject) {
            let mtm = MainThreadMarker::from(self);
            NSApplication::sharedApplication(mtm).terminate(None);
        }

        #[unsafe(method(renderTick:))]
        fn render_tick(&self, _timer: &NSTimer) {
            let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                return;
            };
            let Some(state) = guard.as_mut() else {
                return;
            };
            state.render_timer = None;
            state.overlays.flush(&state.drawing, state.locked);
            state.last_render = Instant::now();
        }

        #[unsafe(method(editTimerFired:))]
        fn edit_timer_fired(&self, _timer: &NSTimer) {
            let now = Instant::now();
            let needs_render = {
                let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                state.edit_timer = None;
                if state.edit_deadline.is_some_and(|deadline| now >= deadline) {
                    state.finish_edit_hold(now)
                } else {
                    false
                }
            };
            if needs_render {
                self.flush_now();
            }
        }

        #[unsafe(method(checkAccessibility:))]
        fn check_accessibility(&self, _timer: &NSTimer) {
            if !is_accessibility_trusted(false) {
                return;
            }
            let ptr = (self as *const Controller as *mut Controller).cast::<c_void>();
            let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                return;
            };
            let Some(state) = guard.as_mut() else {
                return;
            };
            if state.event_tap.is_none() {
                if let Some(tap) = EventTap::install(Some(event_tap_callback), ptr) {
                    state.event_tap = Some(tap);
                    state.tray.set_needs_accessibility(false);
                    if let Some(timer) = state.accessibility_timer.take() {
                        timer.invalidate();
                    }
                }
            }
        }

        #[unsafe(method(screensChanged:))]
        fn screens_changed(&self, _notification: &NSNotification) {
            let mtm = MainThreadMarker::from(self);
            {
                let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                state.finish_hold();
                state.overlays.sync_screens(mtm, &mut state.drawing);
                state.overlays.mark_all_dirty();
            }
            self.flush_now();
        }

        #[unsafe(method(screenLocked:))]
        fn screen_locked(&self, _notification: &NSNotification) {
            {
                let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                state.finish_hold();
                state.cancel_edit_timer();
                state.edit_deadline = None;
                state.input.reset();
                state.locked = true;
            }
            self.flush_now();
        }

        #[unsafe(method(screenUnlocked:))]
        fn screen_unlocked(&self, _notification: &NSNotification) {
            {
                let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                state.locked = false;
                state.overlays.mark_all_dirty();
            }
            self.flush_now();
        }
    }
);

impl Controller {
    fn new(mtm: MainThreadMarker, settings_path: PathBuf, settings: Settings) -> Retained<Self> {
        let this = mtm.alloc().set_ivars(ControllerIvars {
            startup: RefCell::new(Some((settings_path, settings))),
            state: RefCell::new(None),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn update_settings(&self, mutate: impl FnOnce(&mut Settings)) {
        let (path, mut settings) = {
            let Ok(guard) = self.ivars().state.try_borrow() else {
                return;
            };
            let Some(state) = guard.as_ref() else {
                return;
            };
            (state.settings_path.clone(), state.settings)
        };
        mutate(&mut settings);
        match settings.save(&path) {
            Ok(()) => {
                let needs_render = {
                    let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                        return;
                    };
                    let Some(state) = guard.as_mut() else {
                        return;
                    };
                    state.apply_settings(settings)
                };
                if needs_render {
                    self.flush_now();
                }
            }
            Err(error) => {
                let message = format!("Não foi possível salvar as preferências. {error:#}");
                eprintln!("demotool: {message}");
                notify_error(message);
            }
        }
    }

    fn flush_now(&self) {
        let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        if let Some(timer) = state.render_timer.take() {
            timer.invalidate();
        }
        state.overlays.flush(&state.drawing, state.locked);
        state.last_render = Instant::now();
    }

    fn schedule_render(&self) {
        let delay = {
            let Ok(guard) = self.ivars().state.try_borrow() else {
                return;
            };
            let Some(state) = guard.as_ref() else {
                return;
            };
            if state.render_timer.is_some() || !state.overlays.has_dirty() {
                return;
            }
            FRAME_INTERVAL.saturating_sub(state.last_render.elapsed())
        };
        let timer = unsafe {
            NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                delay.as_secs_f64(),
                self,
                sel!(renderTick:),
                None,
                false,
            )
        };
        unsafe {
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        if let Ok(mut guard) = self.ivars().state.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                state.render_timer = Some(timer);
            }
        }
    }

    fn schedule_edit_timer(&self) {
        let timer = unsafe {
            NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                CLEAR_HOLD.as_secs_f64(),
                self,
                sel!(editTimerFired:),
                None,
                false,
            )
        };
        unsafe {
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        if let Ok(mut guard) = self.ivars().state.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                state.cancel_edit_timer();
                state.edit_timer = Some(timer);
            }
        }
    }

    fn schedule_accessibility_timer(&self) {
        let timer = unsafe {
            NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                ACCESSIBILITY_POLL,
                self,
                sel!(checkAccessibility:),
                None,
                true,
            )
        };
        unsafe {
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
        if let Ok(mut guard) = self.ivars().state.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                state.accessibility_timer = Some(timer);
            }
        }
    }

    fn handle_event(&self, event_type: CGEventType, event: NonNull<CGEvent>) -> bool {
        let mut schedule_render = false;
        let mut schedule_edit = false;
        let consume = {
            let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                return false;
            };
            let Some(state) = guard.as_mut() else {
                return false;
            };

            if event_type == CGEventType::TapDisabledByTimeout
                || event_type == CGEventType::TapDisabledByUserInput
            {
                if let Some(tap) = &state.event_tap {
                    tap.reenable();
                }
                return false;
            }

            let flags = CGEvent::flags(Some(unsafe { event.as_ref() })).0;
            let now = Instant::now();
            let active = state.drawing.active();
            let outcome = match event_type {
                CGEventType::FlagsChanged => {
                    state.input.handle_flags_changed(flags, now, state.locked)
                }
                CGEventType::KeyDown => {
                    let keycode = event_keycode(event);
                    state
                        .input
                        .handle_key_down(keycode, flags, now, state.locked)
                }
                CGEventType::KeyUp => {
                    let keycode = event_keycode(event);
                    state.input.handle_key_up(keycode, state.locked)
                }
                CGEventType::LeftMouseDown => {
                    let location = CGEvent::location(Some(unsafe { event.as_ref() }));
                    state.input.handle_left_mouse_down(location, active)
                }
                CGEventType::LeftMouseUp => {
                    let location = CGEvent::location(Some(unsafe { event.as_ref() }));
                    state.input.handle_left_mouse_up(location, active)
                }
                CGEventType::LeftMouseDragged => {
                    let location = CGEvent::location(Some(unsafe { event.as_ref() }));
                    state.input.handle_left_mouse_dragged(location, active)
                }
                CGEventType::MouseMoved
                | CGEventType::RightMouseDragged
                | CGEventType::OtherMouseDragged => {
                    let location = CGEvent::location(Some(unsafe { event.as_ref() }));
                    state.input.handle_mouse_moved(location, active)
                }
                CGEventType::RightMouseDown
                | CGEventType::RightMouseUp
                | CGEventType::OtherMouseDown
                | CGEventType::OtherMouseUp => state.input.handle_other_mouse_button(active),
                _ => return false,
            };

            match outcome.action {
                InputAction::None => {}
                InputAction::StartDraw => {
                    state.drawing.start(state.settings.brush);
                    state.cursor.set_hidden(true);
                    if let Some(loc) = current_pointer_location() {
                        if let Some((screen, point)) = state.overlays.locate(loc) {
                            state.drawing.enter(screen, point);
                            state.overlays.mark_dirty_screens(None, Some(screen));
                            schedule_render = true;
                        }
                    }
                }
                InputAction::StopDraw => {
                    schedule_render = state.finish_hold();
                }
                InputAction::StartEdit => {
                    if state.edit_deadline.is_none() {
                        state.edit_deadline = Some(Instant::now() + CLEAR_HOLD);
                        schedule_edit = true;
                    }
                }
                InputAction::StopEdit => {
                    schedule_render = state.finish_edit_hold(Instant::now());
                }
                InputAction::ControlReleased => {
                    let a = state.finish_hold();
                    let b = state.finish_edit_hold(Instant::now());
                    schedule_render = a || b;
                }
                InputAction::MouseButton { pressed, location } => {
                    let previous = state.drawing.pointer_screen();
                    if let Some((screen, point)) = state.overlays.locate(location) {
                        if previous.is_none() {
                            state.drawing.enter(screen, point);
                        } else {
                            state.drawing.motion(screen, point);
                        }
                    }
                    state.drawing.draw_button(pressed);
                    let current = state.drawing.pointer_screen();
                    state.overlays.mark_dirty_screens(previous, current);
                    schedule_render = true;
                }
                InputAction::MouseMove(location) => {
                    let previous = state.drawing.pointer_screen();
                    if let Some((screen, point)) = state.overlays.locate(location) {
                        if previous.is_none() {
                            state.drawing.enter(screen, point);
                        } else {
                            state.drawing.motion(screen, point);
                        }
                    } else {
                        state.drawing.leave();
                    }
                    let current = state.drawing.pointer_screen();
                    state.overlays.mark_dirty_screens(previous, current);
                    schedule_render = true;
                }
            }

            outcome.consume
        };

        if schedule_edit {
            self.schedule_edit_timer();
        }
        if schedule_render {
            self.schedule_render();
        }
        consume
    }
}

unsafe extern "C-unwind" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    if user_info.is_null() {
        return event.as_ptr();
    }
    let controller = unsafe { &*(user_info.cast::<Controller>()) };
    if controller.handle_event(event_type, event) {
        ptr::null_mut()
    } else {
        event.as_ptr()
    }
}

fn lock_path() -> Result<PathBuf> {
    let home = env::var_os("HOME").context("diretório HOME indisponível")?;
    Ok(PathBuf::from(home).join("Library/Caches/demotool.lock"))
}

fn notify_error(message: String) {
    std::thread::spawn(move || {
        let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{escaped}\" with title \"demotool\"");
        let _ = Process::new("osascript").args(["-e", &script]).status();
    });
}

pub fn run(settings_path: PathBuf, settings: Settings) -> Result<()> {
    let lock_file_path = lock_path()?;
    if let Some(parent) = lock_file_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_file_path)?;
    match _lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
        Err(error) => return Err(error).context("não foi possível bloquear a instância"),
    }

    let mtm = MainThreadMarker::new().context("macOS requer execução na thread principal")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let controller = Controller::new(mtm, settings_path, settings);
    app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));

    app.run();

    if let Some(mut state) = controller.ivars().state.borrow_mut().take() {
        state.shutdown();
    }
    Ok(())
}
