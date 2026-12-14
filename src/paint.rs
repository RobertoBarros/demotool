use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::drawing::{Color, Drawing, Point, Screen};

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
    color: Color,
    transform: Transform,
    bgra: bool,
) {
    for (radius, rgb) in [(8.0, DARK), (6.75, LIGHT), (5.5, color.swatch().1)] {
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

pub fn render(pixels: &mut PixmapMut<'_>, drawing: &Drawing, screen: Screen, transform: Transform) {
    for (color, points) in drawing.strokes(screen) {
        let mut path = PathBuilder::new();
        let [Point(x, y), tail @ ..] = points else {
            continue;
        };
        path.move_to(*x, *y);
        for &Point(x, y) in tail {
            path.line_to(x, y);
        }
        if let Some(path) = path.finish() {
            for (width, rgb) in [(9.0, DARK), (7.0, LIGHT), (5.0, color.swatch().1)] {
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

    if let Some((point, color)) = drawing.pointer(screen) {
        dot(pixels, point, color, transform, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Pixmap;

    #[test]
    fn pointer_and_stroke_use_the_selected_brush_color() {
        let mut drawing = Drawing::default();
        drawing.start(Color::Blue);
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

        drawing.set_brush_color(Color::Pink);
        pixels.fill(tiny_skia::Color::TRANSPARENT);
        render(&mut pixels.as_mut(), &drawing, 1, Transform::identity());
        for (x, color) in [(20, Color::Blue), (48, Color::Pink)] {
            let offset = (12 * 64 + x) * 4;
            let [r, g, b] = color.swatch().1;
            assert_eq!(&pixels.data()[offset..offset + 4], &[b, g, r, 255]);
        }
    }
}
