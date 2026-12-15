use std::{
    path::Path,
    time::{Duration, Instant},
};

use crate::core::{
    drawing::{BrushSize, Color, Drawing, Point, Screen},
    settings::Settings,
};

pub const APP_NAME: &str = "demotool";
pub const CLEAR_HOLD: Duration = Duration::from_millis(500);

pub mod menu {
    use crate::core::drawing::BrushSize;

    pub const BRUSH_COLOR: &str = "Cor do pincel";
    pub const BRUSH_SIZE: &str = "Espessura do pincel";
    pub const AUTOSTART: &str = "Iniciar automaticamente";
    pub const QUIT: &str = "Encerrar";

    pub fn brush_size_label(size: BrushSize) -> String {
        format!("{} px", size.width())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuCommand {
    Color(Color),
    BrushSize(BrushSize),
    ToggleAutostart,
    Quit,
}

#[derive(Debug, PartialEq)]
pub enum MenuResult {
    Updated { settings: Settings, redraw: bool },
    SaveFailed(String),
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DirtyScreens {
    #[default]
    None,
    Pair(Option<Screen>, Option<Screen>),
    All,
}

impl DirtyScreens {
    pub fn includes(self, screen: Screen) -> bool {
        match self {
            Self::None => false,
            Self::Pair(a, b) => a == Some(screen) || b == Some(screen),
            Self::All => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditOutcome {
    pub changed: bool,
    pub stopped_draw: bool,
}

pub struct Session {
    settings: Settings,
    drawing: Drawing,
    edit_deadline: Option<Instant>,
    locked: bool,
}

impl Session {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            drawing: Drawing::default(),
            edit_deadline: None,
            locked: false,
        }
    }

    pub fn drawing(&self) -> &Drawing {
        &self.drawing
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn capture_active(&self) -> bool {
        !self.locked && self.drawing.active()
    }

    pub fn screen_visible(&self, screen: Screen) -> bool {
        !self.locked && self.drawing.visible(screen)
    }

    pub fn edit_timeout(&self, now: Instant) -> Option<Duration> {
        self.edit_deadline
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    pub fn start_draw(&mut self) -> bool {
        if self.locked {
            return false;
        }
        self.drawing.start(self.settings.brush);
        true
    }

    pub fn stop_draw(&mut self) -> bool {
        if self.drawing.active() {
            self.drawing.finish();
            true
        } else {
            false
        }
    }

    pub fn start_edit(&mut self, now: Instant) -> Option<Instant> {
        if self.locked || self.edit_deadline.is_some() {
            return None;
        }
        let deadline = now + CLEAR_HOLD;
        self.edit_deadline = Some(deadline);
        Some(deadline)
    }

    pub fn finish_edit(&mut self, now: Instant) -> EditOutcome {
        let Some(deadline) = self.edit_deadline.take() else {
            return EditOutcome::default();
        };
        let stopped_draw = if now < deadline {
            self.drawing.undo();
            false
        } else {
            let stopped = self.stop_draw();
            self.drawing.clear();
            stopped
        };
        EditOutcome {
            changed: true,
            stopped_draw,
        }
    }

    pub fn poll_edit(&mut self, now: Instant) -> EditOutcome {
        if self.edit_deadline.is_some_and(|deadline| now >= deadline) {
            self.finish_edit(now)
        } else {
            EditOutcome::default()
        }
    }

    pub fn release_modifier(&mut self, now: Instant) -> EditOutcome {
        let stopped_draw = self.stop_draw();
        let edit = self.finish_edit(now);
        EditOutcome {
            changed: stopped_draw || edit.changed,
            stopped_draw: stopped_draw || edit.stopped_draw,
        }
    }

    pub fn cancel_shortcuts(&mut self) -> bool {
        self.edit_deadline = None;
        self.stop_draw()
    }

    pub fn set_locked(&mut self, locked: bool) -> bool {
        if locked {
            self.locked = true;
            self.cancel_shortcuts()
        } else {
            self.locked = false;
            false
        }
    }

    pub fn pointer_enter(&mut self, screen: Screen, point: Point) -> DirtyScreens {
        let previous = self.drawing.pointer_screen();
        self.drawing.enter(screen, point);
        DirtyScreens::Pair(previous, self.drawing.pointer_screen())
    }

    pub fn pointer_move(&mut self, screen: Screen, point: Point) -> DirtyScreens {
        let previous = self.drawing.pointer_screen();
        self.drawing.motion(screen, point);
        DirtyScreens::Pair(previous, self.drawing.pointer_screen())
    }

    pub fn pointer_leave(&mut self) -> DirtyScreens {
        let previous = self.drawing.pointer_screen();
        self.drawing.leave();
        DirtyScreens::Pair(previous, self.drawing.pointer_screen())
    }

    pub fn draw_button(&mut self, pressed: bool) {
        self.drawing.draw_button(pressed);
    }

    pub fn pointer_move_at(&mut self, location: Option<(Screen, Point)>) -> DirtyScreens {
        if let Some((screen, point)) = location {
            if self.drawing.pointer_screen().is_none() {
                self.pointer_enter(screen, point)
            } else {
                self.pointer_move(screen, point)
            }
        } else {
            self.pointer_leave()
        }
    }

    pub fn pointer_button_at(
        &mut self,
        pressed: bool,
        location: Option<(Screen, Point)>,
    ) -> DirtyScreens {
        let dirty = if let Some((screen, point)) = location {
            if self.drawing.pointer_screen().is_none() {
                self.pointer_enter(screen, point)
            } else {
                self.pointer_move(screen, point)
            }
        } else {
            let current = self.drawing.pointer_screen();
            DirtyScreens::Pair(current, current)
        };
        self.draw_button(pressed);
        dirty
    }

    pub fn remove_screen(&mut self, screen: Screen) -> bool {
        let stopped = self.stop_draw();
        self.drawing.remove_screen(screen);
        stopped
    }

    pub fn apply_settings(&mut self, settings: Settings) -> bool {
        let brush_changed = self.settings.brush != settings.brush;
        if brush_changed {
            self.drawing.set_brush(settings.brush);
        }
        self.settings = settings;
        brush_changed
    }

    pub fn handle_menu_command(
        &mut self,
        command: MenuCommand,
        settings_path: &Path,
    ) -> MenuResult {
        let mut next = self.settings;
        match command {
            MenuCommand::Color(color) => next.brush.color = color,
            MenuCommand::BrushSize(size) => next.brush.size = size,
            MenuCommand::ToggleAutostart => next.autostart = !next.autostart,
            MenuCommand::Quit => return MenuResult::Quit,
        }
        match next.save(settings_path) {
            Ok(()) => {
                let redraw = self.apply_settings(next);
                MenuResult::Updated {
                    settings: next,
                    redraw,
                }
            }
            Err(error) => MenuResult::SaveFailed(format!(
                "Não foi possível salvar as preferências. {error:#}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::drawing::Brush;

    fn add_stroke(session: &mut Session, screen: Screen) {
        assert!(session.start_draw());
        session.pointer_enter(screen, Point(1.0, 1.0));
        session.draw_button(true);
        session.pointer_move(screen, Point(10.0, 10.0));
        session.draw_button(false);
        assert!(session.stop_draw());
    }

    #[test]
    fn short_edit_tap_undoes_last_stroke_and_long_hold_clears_all() {
        let mut session = Session::new(Settings::default());
        add_stroke(&mut session, 1);
        add_stroke(&mut session, 1);
        assert_eq!(session.drawing().strokes(1).count(), 2);

        let t0 = Instant::now();
        assert!(session.start_edit(t0).is_some());
        assert!(session.start_edit(t0 + Duration::from_millis(10)).is_none());
        let outcome = session.finish_edit(t0 + Duration::from_millis(100));
        assert_eq!(
            outcome,
            EditOutcome {
                changed: true,
                stopped_draw: false,
            }
        );
        assert_eq!(session.drawing().strokes(1).count(), 1);

        // Hold edit past CLEAR_HOLD while drawing: poll_edit stops drawing and clears all strokes.
        assert!(session.start_draw());
        session.pointer_enter(1, Point(2.0, 2.0));
        assert!(session.start_edit(t0).is_some());
        assert_eq!(
            session.poll_edit(t0 + CLEAR_HOLD - Duration::from_millis(1)),
            EditOutcome::default()
        );
        assert_eq!(
            session.poll_edit(t0 + CLEAR_HOLD),
            EditOutcome {
                changed: true,
                stopped_draw: true,
            }
        );
        assert!(!session.capture_active());
        assert!(!session.screen_visible(1));
    }

    #[test]
    fn locking_hides_overlays_cancels_shortcuts_and_blocks_new_input() {
        let mut session = Session::new(Settings::default());
        add_stroke(&mut session, 1);
        assert!(session.screen_visible(1));

        let t0 = Instant::now();
        assert!(session.start_draw());
        assert!(session.start_edit(t0).is_some());
        assert!(session.set_locked(true));

        assert!(!session.capture_active());
        assert!(!session.screen_visible(1));
        assert!(!session.start_draw());
        assert!(session.start_edit(t0).is_none());
        assert_eq!(session.poll_edit(t0 + CLEAR_HOLD), EditOutcome::default());

        session.set_locked(false);
        assert!(session.screen_visible(1));
    }

    #[test]
    fn menu_commands_persist_settings_and_update_active_brush() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut session = Session::new(Settings::default());
        assert!(session.start_draw());
        session.pointer_enter(1, Point(5.0, 5.0));

        let result = session.handle_menu_command(MenuCommand::Color(Color::Cyan), &path);
        assert_eq!(
            result,
            MenuResult::Updated {
                settings: Settings {
                    brush: Brush {
                        color: Color::Cyan,
                        size: BrushSize::Medium,
                    },
                    autostart: true,
                },
                redraw: true,
            }
        );
        assert_eq!(
            session.drawing().pointer(1),
            Some((
                Point(5.0, 5.0),
                Brush {
                    color: Color::Cyan,
                    size: BrushSize::Medium,
                }
            ))
        );

        let result = session.handle_menu_command(MenuCommand::ToggleAutostart, &path);
        assert_eq!(
            result,
            MenuResult::Updated {
                settings: Settings {
                    brush: Brush {
                        color: Color::Cyan,
                        size: BrushSize::Medium,
                    },
                    autostart: false,
                },
                redraw: false,
            }
        );
        assert_eq!(Settings::load(&path).unwrap().autostart, false);
        assert_eq!(
            session.handle_menu_command(MenuCommand::Quit, &path),
            MenuResult::Quit
        );
    }

    #[test]
    fn release_modifier_stops_both_draw_and_edit_holds() {
        let mut session = Session::new(Settings::default());
        add_stroke(&mut session, 1);
        let t0 = Instant::now();
        assert!(session.start_draw());
        assert!(session.start_edit(t0).is_some());

        let outcome = session.release_modifier(t0 + Duration::from_millis(50));
        assert_eq!(
            outcome,
            EditOutcome {
                changed: true,
                stopped_draw: true,
            }
        );
        assert!(!session.capture_active());
        assert!(!session.screen_visible(1));
    }
}
