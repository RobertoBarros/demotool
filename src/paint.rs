use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::drawing::{Brush, Drawing, Point, Screen};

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

pub fn render(pixels: &mut PixmapMut<'_>, drawing: &Drawing, screen: Screen, transform: Transform) {
    for (brush, points) in drawing.strokes(screen) {
        let mut path = PathBuilder::new();
        let [Point(x, y), tail @ ..] = points else {
            continue;
        };
        path.move_to(*x, *y);
        for &Point(x, y) in tail {
            path.line_to(x, y);
        }
        if let Some(path) = path.finish() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::{BrushSize, Color};
    use tiny_skia::Pixmap;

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
