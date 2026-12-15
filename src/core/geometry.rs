use crate::core::drawing::{Point, Screen};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

pub fn locate_point(
    screens: impl IntoIterator<Item = (Screen, ScreenRect)>,
    x: f64,
    y: f64,
) -> Option<(Screen, Point)> {
    let mut best: Option<(Screen, ScreenRect, f64)> = None;
    for (screen, bounds) in screens {
        if bounds.contains(x, y) {
            return Some((screen, Point((x - bounds.x) as f32, (y - bounds.y) as f32)));
        }
        let cx = x.clamp(bounds.x, bounds.x + bounds.width);
        let cy = y.clamp(bounds.y, bounds.y + bounds.height);
        let dist_sq = (x - cx).powi(2) + (y - cy).powi(2);
        if best.is_none_or(|(_, _, best_dist)| dist_sq < best_dist) {
            best = Some((screen, bounds, dist_sq));
        }
    }
    best.map(|(screen, bounds, _)| {
        let local_x = (x - bounds.x).clamp(0.0, bounds.width) as f32;
        let local_y = (y - bounds.y).clamp(0.0, bounds.height) as f32;
        (screen, Point(local_x, local_y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_points_across_multiple_displays_including_negative_origins() {
        let screens = [
            (1, ScreenRect::new(0.0, 0.0, 1440.0, 900.0)),
            (2, ScreenRect::new(-1920.0, -100.0, 1920.0, 1080.0)),
        ];

        assert_eq!(
            locate_point(screens, 200.0, 300.0),
            Some((1, Point(200.0, 300.0)))
        );
        assert_eq!(
            locate_point(screens, -100.0, 50.0),
            Some((2, Point(1820.0, 150.0)))
        );
        // Rightmost pixel edge clamps cleanly onto the primary screen.
        assert_eq!(
            locate_point(screens, 1440.0, 900.0),
            Some((1, Point(1440.0, 900.0)))
        );
    }

    #[test]
    fn returns_none_when_no_screens_exist() {
        assert_eq!(locate_point([], 10.0, 20.0), None);
    }
}
