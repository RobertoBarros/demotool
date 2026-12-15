use tiny_skia::{
    LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapMut, Stroke, Transform,
};

use crate::core::drawing::{Brush, Color, Drawing, Point, Screen};

const DARK: [u8; 3] = [18, 18, 18];
const LIGHT: [u8; 3] = [250, 250, 250];

fn paint([r, g, b]: [u8; 3], bgra: bool) -> Paint<'static> {
    let mut paint = Paint::default();
    let (r, b) = if bgra { (b, r) } else { (r, b) };
    paint.set_color_rgba8(r, g, b, 255);
    paint
}

pub fn dot(
    pixels: &mut PixmapMut<'_>,
    Point(x, y): Point,
    brush: Brush,
    transform: Transform,
    bgra: bool,
) {
    let radius = f32::from(brush.size.width()) / 2.0 + 3.0;
    for (radius, rgb) in [
        (radius + 2.5, DARK),
        (radius + 1.25, LIGHT),
        (radius, brush.color.swatch().1),
    ] {
        if let Some(circle) = PathBuilder::from_circle(x, y, radius) {
            pixels.fill_path(
                &circle,
                &paint(rgb, bgra),
                tiny_skia::FillRule::Winding,
                transform,
                None,
            );
        }
    }
}

fn project(Point(x, y): Point, Point(ax, ay): Point, Point(bx, by): Point) -> Point {
    let dx = bx - ax;
    let dy = by - ay;
    let length_squared = dx * dx + dy * dy;
    let t = ((x - ax) * dx + (y - ay) * dy) / length_squared.max(f32::MIN_POSITIVE);
    let t = t.clamp(0.0, 1.0);
    Point(ax + t * dx, ay + t * dy)
}

fn retained_points(points: &[Point]) -> Vec<usize> {
    const TOLERANCE: f32 = 2.0;
    // Remove departures of up to two logical pixels, with a smaller tolerance
    // for short spans so small strokes and loops remain visible.
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut pending = vec![(0, points.len() - 1)];
    while let Some((start, end)) = pending.pop() {
        let Point(x, y) = points[start];
        let dx = points[end].0 - x;
        let dy = points[end].1 - y;
        let length_squared = dx * dx + dy * dy;
        let mut farthest = None;
        let mut max_distance = (TOLERANCE * TOLERANCE).min(length_squared / 16.0);
        for (index, &point @ Point(px, py)) in points.iter().enumerate().take(end).skip(start + 1) {
            let Point(nearest_x, nearest_y) = project(point, points[start], points[end]);
            let error_x = px - nearest_x;
            let error_y = py - nearest_y;
            let distance = error_x * error_x + error_y * error_y;
            if distance > max_distance {
                max_distance = distance;
                farthest = Some(index);
            }
        }
        if let Some(index) = farthest {
            keep[index] = true;
            pending.push((start, index));
            pending.push((index, end));
        }
    }
    keep.into_iter()
        .enumerate()
        .filter_map(|(index, keep)| keep.then_some(index))
        .collect()
}

fn smooth_points(mut points: &[Point]) -> Vec<Point> {
    const WINDOW_LENGTH: f32 = 64.0;
    const WINDOW_SAMPLES: usize = 128;

    let Some(&first) = points.first() else {
        return Vec::new();
    };
    let mut controls = vec![first];
    let mut window = Vec::new();
    while points.len() > 1 {
        let mut distance = 0.0;
        let mut end = 0;
        for pair in points.windows(2).take(WINDOW_SAMPLES - 1) {
            end += 1;
            distance += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
            if distance >= WINDOW_LENGTH {
                break;
            }
        }
        window.clear();
        window.extend_from_slice(&points[..=end]);
        window[0] = controls[controls.len() - 1];
        let retained = retained_points(&window);
        if end == points.len() - 1 {
            controls.extend(retained.into_iter().skip(1).map(|index| window[index]));
            break;
        }

        // Commit the first half using the second half as lookahead. Cut on the
        // fitted line so a window boundary doesn't force a raw sample back in.
        let split = (end / 2).max(1);
        let next = retained.partition_point(|&index| index < split);
        controls.extend(retained[1..next].iter().map(|&index| window[index]));
        let anchor = project(
            window[split],
            window[retained[next - 1]],
            window[retained[next]],
        );
        controls.push(anchor);
        points = &points[split..];
    }
    controls.dedup();
    controls
}

fn stroke_path(points: &[Point]) -> Option<Path> {
    const CORNER_LENGTH: f32 = 4.0;

    let controls = smooth_points(points);
    let &[
        first @ Point(first_x, first_y),
        ref corners @ ..,
        last @ Point(last_x, last_y),
    ] = controls.as_slice()
    else {
        return None;
    };
    // Round each join across at most four pixels on either side, without
    // extending into the rounding at the other end of a short segment.
    let toward = |Point(x, y): Point, Point(nx, ny): Point| {
        let dx = nx - x;
        let dy = ny - y;
        let fraction = (CORNER_LENGTH / dx.hypot(dy)).min(0.5);
        Point(x + fraction * dx, y + fraction * dy)
    };
    let mut path = PathBuilder::new();
    path.move_to(first_x, first_y);
    let mut corners = corners.iter().copied().peekable();
    let mut previous = first;
    while let Some(corner @ Point(x, y)) = corners.next() {
        let next = corners.peek().copied().unwrap_or(last);
        let Point(entry_x, entry_y) = toward(corner, previous);
        let Point(exit_x, exit_y) = toward(corner, next);
        path.line_to(entry_x, entry_y);
        path.quad_to(x, y, exit_x, exit_y);
        previous = corner;
    }
    path.line_to(last_x, last_y);
    path.finish()
}

pub fn render(pixels: &mut PixmapMut<'_>, drawing: &Drawing, screen: Screen, transform: Transform) {
    for (brush, points) in drawing.strokes(screen) {
        if let Some(path) = stroke_path(points) {
            let width = f32::from(brush.size.width());
            for (width, rgb) in [
                (width + 4.0, DARK),
                (width + 2.0, LIGHT),
                (width, brush.color.swatch().1),
            ] {
                let stroke = Stroke {
                    width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                pixels.stroke_path(&path, &paint(rgb, true), &stroke, transform, None);
            }
        }
    }

    if let Some((point, brush)) = drawing.pointer(screen) {
        dot(pixels, point, brush, transform, true);
    }
}

pub fn status_icon() -> Pixmap {
    let mut pixmap = Pixmap::new(32, 32).expect("fixed icon size");
    dot(
        &mut pixmap.as_mut(),
        Point(8.0, 8.0),
        Brush::default(),
        Transform::from_scale(2.0, 2.0),
        false,
    );
    pixmap
}

pub fn swatch_icon(color: Color, size: u32, scale: f32) -> Pixmap {
    let mut pixmap = Pixmap::new(size, size).expect("fixed icon size");
    let center = size as f32 / (2.0 * scale);
    dot(
        &mut pixmap.as_mut(),
        Point(center, center),
        Brush {
            color,
            ..Brush::default()
        },
        Transform::from_scale(scale, scale),
        false,
    );
    pixmap
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::drawing::{BrushSize, Color};

    #[test]
    fn moving_the_tip_does_not_shift_earlier_parts_of_the_stroke() {
        let mut drawing = Drawing::default();
        drawing.start(Brush::default());
        drawing.enter(1, Point(8.0, 12.0));
        drawing.draw_button(true);
        for step in 0..16 {
            let x = 8.0 + step as f32 * 12.0;
            let y = 12.0 + step as f32 * 2.0;
            drawing.motion(1, Point(x + 11.0, y));
            drawing.motion(1, Point(x + 12.0, y + 2.0));
        }

        let mut before = Pixmap::new(224, 56).unwrap();
        render(&mut before.as_mut(), &drawing, 1, Transform::identity());

        drawing.motion(1, Point(211.0, 44.0));
        let mut after = Pixmap::new(224, 56).unwrap();
        render(&mut after.as_mut(), &drawing, 1, Transform::identity());

        for y in 0..56 {
            let start = y * 224 * 4;
            let end = start + 100 * 4;
            assert!(
                before.data()[start..end] == after.data()[start..end],
                "row {y}"
            );
        }

        drawing.finish();
        after.fill(tiny_skia::Color::TRANSPARENT);
        render(&mut after.as_mut(), &drawing, 1, Transform::identity());
        assert_eq!(after.pixel(211, 44).unwrap().alpha(), 255);
    }

    #[test]
    fn smooths_the_centerline_of_a_shallow_diagonal() {
        let mut drawing = Drawing::default();
        drawing.start(Brush::default());
        drawing.enter(1, Point(8.0, 12.0));
        drawing.draw_button(true);
        for step in 0..6 {
            let x = 8.0 + step as f32 * 12.0;
            let y = 12.0 + step as f32 * 2.0;
            drawing.motion(1, Point(x + 11.0, y));
            drawing.motion(1, Point(x + 12.0, y + 2.0));
        }
        drawing.finish();

        let mut pixels = Pixmap::new(88, 40).unwrap();
        render(&mut pixels.as_mut(), &drawing, 1, Transform::identity());

        for x in [18, 30, 42, 54, 66] {
            let (weight, moment) = (0..40).fold((0.0, 0.0), |(weight, moment), y| {
                let alpha = f32::from(pixels.pixel(x, y).unwrap().alpha());
                (weight + alpha, moment + alpha * (y as f32 + 0.5))
            });
            let expected_y = 12.0 + (x as f32 + 0.5 - 8.0) / 6.0;
            assert!((moment / weight - expected_y).abs() < 0.6);
        }
    }

    #[test]
    fn pointer_and_stroke_use_the_selected_brush_color() {
        let mut drawing = Drawing::default();
        drawing.start(Brush {
            color: Color::Blue,
            ..Brush::default()
        });
        drawing.enter(1, Point(10.0, 12.0));
        drawing.draw_button(true);
        drawing.motion(1, Point(30.0, 12.0));
        drawing.draw_button(false);
        drawing.motion(1, Point(48.0, 12.0));

        let mut pixels = Pixmap::new(64, 24).unwrap();
        render(&mut pixels.as_mut(), &drawing, 1, Transform::identity());

        let [r, g, b] = Color::Blue.swatch().1;
        for x in [20, 48] {
            let offset = (12 * 64 + x) * 4;
            assert_eq!(&pixels.data()[offset..offset + 4], &[b, g, r, 255]);
        }

        drawing.set_brush(Brush {
            color: Color::Pink,
            ..Brush::default()
        });
        pixels.fill(tiny_skia::Color::TRANSPARENT);
        render(&mut pixels.as_mut(), &drawing, 1, Transform::identity());
        for (x, color) in [(20, Color::Blue), (48, Color::Pink)] {
            let offset = (12 * 64 + x) * 4;
            let [r, g, b] = color.swatch().1;
            assert_eq!(&pixels.data()[offset..offset + 4], &[b, g, r, 255]);
        }
    }

    #[test]
    fn changing_brush_size_only_affects_the_pointer_and_new_strokes() {
        let mut drawing = Drawing::default();
        drawing.start(Brush {
            size: BrushSize::ExtraThin,
            ..Brush::default()
        });
        drawing.enter(1, Point(10.0, 12.0));
        drawing.draw_button(true);
        drawing.motion(1, Point(30.0, 12.0));
        drawing.draw_button(false);

        drawing.set_brush(Brush {
            size: BrushSize::ExtraThick,
            ..Brush::default()
        });
        drawing.enter(1, Point(10.0, 36.0));
        drawing.draw_button(true);
        drawing.motion(1, Point(30.0, 36.0));
        drawing.draw_button(false);
        drawing.motion(1, Point(48.0, 36.0));

        let mut pixels = Pixmap::new(64, 50).unwrap();
        render(&mut pixels.as_mut(), &drawing, 1, Transform::identity());

        assert_eq!(pixels.pixel(20, 15).unwrap().alpha(), 0);
        let [r, g, b] = Color::Orange.swatch().1;
        let expected = tiny_skia::ColorU8::from_rgba(b, g, r, 255).premultiply();
        assert_eq!(pixels.pixel(20, 41), Some(expected));
        assert_eq!(pixels.pixel(48, 43), Some(expected));
    }
}
