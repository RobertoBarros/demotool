use serde::{Deserialize, Serialize};

pub type Screen = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point(pub f32, pub f32);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Color {
    #[default]
    Orange,
    Yellow,
    Lime,
    Cyan,
    Blue,
    Pink,
    White,
    Black,
}

impl Color {
    pub const ALL: [Self; 8] = [
        Self::Orange,
        Self::Yellow,
        Self::Lime,
        Self::Cyan,
        Self::Blue,
        Self::Pink,
        Self::White,
        Self::Black,
    ];

    pub fn swatch(self) -> (&'static str, [u8; 3]) {
        match self {
            Self::Orange => ("Laranja", [0xff, 0x7a, 0x18]),
            Self::Yellow => ("Amarelo", [0xff, 0xd6, 0x0a]),
            Self::Lime => ("Verde-lima", [0xa3, 0xe6, 0x35]),
            Self::Cyan => ("Ciano", [0x22, 0xd3, 0xee]),
            Self::Blue => ("Azul", [0x3b, 0x82, 0xf6]),
            Self::Pink => ("Rosa", [0xf4, 0x72, 0xb6]),
            Self::White => ("Branco", [0xff, 0xff, 0xff]),
            Self::Black => ("Preto", [0, 0, 0]),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BrushSize {
    ExtraThin,
    Thin,
    #[default]
    Medium,
    Thick,
    ExtraThick,
}

impl BrushSize {
    pub const ALL: [Self; 5] = [
        Self::ExtraThin,
        Self::Thin,
        Self::Medium,
        Self::Thick,
        Self::ExtraThick,
    ];

    pub fn width(self) -> u8 {
        match self {
            Self::ExtraThin => 1,
            Self::Thin => 3,
            Self::Medium => 5,
            Self::Thick => 9,
            Self::ExtraThick => 13,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Brush {
    pub color: Color,
    #[serde(rename = "brush-size")]
    pub size: BrushSize,
}

struct Segment {
    screen: Screen,
    points: Vec<Point>,
}

struct Stroke {
    brush: Brush,
    segments: Vec<Segment>,
}

#[derive(Default)]
pub struct Drawing {
    history: Vec<Stroke>,
    active_brush: Option<Brush>,
    stroke: Option<Stroke>,
    pointer: Option<(Screen, Point)>,
    continue_segment: bool,
}

impl Drawing {
    pub fn active(&self) -> bool {
        self.active_brush.is_some()
    }

    pub fn start(&mut self, brush: Brush) {
        self.active_brush.get_or_insert(brush);
    }

    pub fn set_brush(&mut self, brush: Brush) {
        if let Some(active) = &mut self.active_brush {
            *active = brush;
        }
    }

    pub fn enter(&mut self, screen: Screen, point: Point) {
        if self.active() {
            self.pointer = Some((screen, point));
            self.continue_segment = false;
        }
    }

    pub fn draw_button(&mut self, pressed: bool) {
        if pressed {
            if let Some(brush) = self.active_brush {
                self.stroke.get_or_insert_with(|| Stroke {
                    brush,
                    segments: Vec::new(),
                });
            }
        } else {
            self.finish_stroke();
        }
    }

    pub fn motion(&mut self, screen: Screen, point: Point) {
        if !self.active() {
            return;
        }
        let prev = self.pointer.replace((screen, point));
        let Some((prev_screen, prev_point)) = prev else {
            return;
        };
        if screen != prev_screen {
            self.continue_segment = false;
            return;
        }
        let Some(stroke) = self.stroke.as_mut() else {
            return;
        };
        if point == prev_point {
            return;
        }
        if self.continue_segment {
            stroke
                .segments
                .last_mut()
                .expect("existing segment")
                .points
                .push(point);
        } else {
            stroke.segments.push(Segment {
                screen,
                points: vec![prev_point, point],
            });
            self.continue_segment = true;
        }
    }

    pub fn leave(&mut self) {
        self.pointer = None;
        self.continue_segment = false;
    }

    pub fn finish(&mut self) {
        self.finish_stroke();
        self.active_brush = None;
        self.pointer = None;
    }

    fn finish_stroke(&mut self) {
        self.continue_segment = false;
        if let Some(stroke) = self
            .stroke
            .take()
            .filter(|stroke| !stroke.segments.is_empty())
        {
            self.history.push(stroke);
        }
    }

    pub fn undo(&mut self) {
        self.history.pop();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn remove_screen(&mut self, screen: Screen) {
        self.finish();
        for stroke in &mut self.history {
            stroke.segments.retain(|segment| segment.screen != screen);
        }
        self.history.retain(|stroke| !stroke.segments.is_empty());
    }

    pub fn pointer(&self, screen: Screen) -> Option<(Point, Brush)> {
        let brush = self.active_brush?;
        self.pointer
            .filter(|(id, _)| *id == screen)
            .map(|(_, point)| (point, brush))
    }

    pub fn pointer_screen(&self) -> Option<Screen> {
        self.pointer.map(|(screen, _)| screen)
    }

    pub fn strokes(&self, screen: Screen) -> impl Iterator<Item = (Brush, &[Point])> {
        self.history
            .iter()
            .chain(self.stroke.iter())
            .flat_map(move |stroke| {
                stroke
                    .segments
                    .iter()
                    .filter(move |segment| segment.screen == screen)
                    .map(move |segment| (stroke.brush, segment.points.as_slice()))
            })
    }

    pub fn visible(&self, screen: Screen) -> bool {
        self.pointer(screen).is_some() || self.strokes(screen).next().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush(color: Color) -> Brush {
        Brush {
            color,
            ..Brush::default()
        }
    }

    fn move_once(drawing: &mut Drawing, screen: Screen) {
        drawing.enter(screen, Point(2.0, 2.0));
        drawing.motion(screen, Point(6.0, 3.0));
    }

    fn drag_once(drawing: &mut Drawing, screen: Screen) {
        drawing.draw_button(true);
        move_once(drawing, screen);
        drawing.draw_button(false);
    }

    #[test]
    fn moving_with_the_shortcut_alone_only_moves_the_pointer() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Orange));
        move_once(&mut drawing, 1);

        assert_eq!(
            drawing.pointer(1),
            Some((Point(6.0, 3.0), brush(Color::Orange)))
        );
        assert_eq!(drawing.strokes(1).count(), 0);
        drawing.finish();
        assert!(!drawing.visible(1));
    }

    #[test]
    fn hold_without_motion_does_not_add_an_undo_step() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Orange));
        drag_once(&mut drawing, 1);
        drawing.finish();
        drawing.start(brush(Color::Blue));
        drawing.enter(1, Point(10.0, 10.0));
        drawing.draw_button(true);
        drawing.draw_button(false);
        assert_eq!(
            drawing.pointer(1),
            Some((Point(10.0, 10.0), brush(Color::Blue)))
        );
        drawing.finish();
        assert_eq!(drawing.pointer(1), None);
        drawing.undo();
        assert!(!drawing.visible(1));
    }

    #[test]
    fn undo_removes_one_drag_across_all_screens() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Orange));
        drag_once(&mut drawing, 1);
        drawing.finish();
        drawing.start(brush(Color::Blue));
        drawing.draw_button(true);
        move_once(&mut drawing, 1);
        drawing.leave();
        move_once(&mut drawing, 2);
        drawing.finish();
        assert_eq!(drawing.strokes(1).count(), 2);
        assert_eq!(drawing.strokes(2).count(), 1);
        drawing.undo();
        assert_eq!(
            drawing.strokes(1).next().map(|(brush, _)| brush.color),
            Some(Color::Orange)
        );
        assert!(!drawing.visible(2));
        drawing.undo();
        drawing.undo();
        assert!(!drawing.visible(1));
    }

    #[test]
    fn clear_during_drawing_waits_for_the_next_hold() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Orange));
        drag_once(&mut drawing, 1);
        drawing.finish();
        drawing.start(brush(Color::Orange));
        drawing.draw_button(true);
        move_once(&mut drawing, 1);
        drawing.clear();
        drawing.motion(1, Point(8.0, 8.0));
        drawing.finish();
        assert!(!drawing.visible(1));
        drawing.start(brush(Color::Orange));
        move_once(&mut drawing, 1);
        assert_eq!(drawing.strokes(1).count(), 0);
        drag_once(&mut drawing, 1);
        assert_eq!(drawing.strokes(1).count(), 1);
    }

    #[test]
    fn unplugging_a_screen_finishes_the_hold_and_preserves_other_screens() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Blue));
        drawing.draw_button(true);
        move_once(&mut drawing, 1);
        drawing.leave();
        move_once(&mut drawing, 2);
        drawing.remove_screen(2);

        assert!(!drawing.active());
        assert!(!drawing.visible(2));
        assert_eq!(
            drawing.strokes(1).next().map(|(brush, _)| brush.color),
            Some(Color::Blue)
        );
        drawing.undo();
        assert!(!drawing.visible(1));
    }

    #[test]
    fn each_drag_has_its_own_undo_step_during_the_same_shortcut_hold() {
        let mut drawing = Drawing::default();
        drawing.start(brush(Color::Orange));
        drawing.enter(1, Point(0.0, 0.0));
        drawing.draw_button(true);
        drawing.motion(1, Point(1.0, 0.0));
        drawing.draw_button(false);
        drawing.motion(1, Point(4.0, 0.0));
        drawing.draw_button(true);
        drawing.motion(1, Point(5.0, 0.0));
        drawing.draw_button(false);

        let paths: Vec<_> = drawing.strokes(1).map(|(_, points)| points).collect();
        assert_eq!(
            paths,
            [
                [Point(0.0, 0.0), Point(1.0, 0.0)],
                [Point(4.0, 0.0), Point(5.0, 0.0)],
            ]
        );
        drawing.undo();
        assert_eq!(
            drawing.strokes(1).next().map(|(_, points)| points),
            Some([Point(0.0, 0.0), Point(1.0, 0.0)].as_slice())
        );
        assert_eq!(drawing.strokes(1).count(), 1);
        assert_eq!(
            drawing.pointer(1),
            Some((Point(5.0, 0.0), brush(Color::Orange)))
        );
        drawing.finish();
        drawing.undo();
        assert!(!drawing.visible(1));
    }
}
