//! One small, cached arrow on both desktops. Its first pixel is the verified location.
use super::color;
use crate::graphics::{Canvas, Color};
use std::sync::OnceLock;
use tiny_skia::{FillRule, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

fn arrow(tint: Color) -> Pixmap {
    let mut map = Pixmap::new(24, 26).unwrap();
    let mut outline = PathBuilder::new();
    outline.move_to(1.25, 1.25);
    outline.line_to(21., 13.);
    outline.quad_to(23., 15., 20., 15.5);
    outline.line_to(13., 16.);
    outline.line_to(9., 23.);
    outline.quad_to(8., 25., 7., 22.);
    outline.close();
    let path = outline.finish().unwrap();
    // Swizzle at the paint boundary for the little-endian Wayland and X buffers.
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let stroke = Stroke {
        width: 3.5,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    map.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    paint.set_color_rgba8(tint[0], tint[1], tint[2], 255);
    map.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    map.data_mut()[..4].copy_from_slice(&tint);
    map
}

pub fn cursor(c: &mut Canvas, label: &str, at: (usize, usize), flip: (bool, bool)) {
    static ARROWS: [OnceLock<Pixmap>; 3] = [const { OnceLock::new() }; 3];
    let map = ARROWS[super::label::palette(label)].get_or_init(|| arrow(color(label)));
    for (index, source) in map.data().as_chunks::<4>().0.iter().enumerate() {
        let axis = |anchor: usize, offset: usize, reverse: bool| {
            if reverse {
                anchor.checked_sub(offset)
            } else {
                anchor.checked_add(offset)
            }
        };
        let Some(x) = axis(at.0, index % 24, flip.0).filter(|x| *x < c.1) else {
            continue;
        };
        let Some(y) = axis(at.1, index / 24, flip.1).filter(|y| *y < c.0.len() / 4 / c.1) else {
            continue;
        };
        let i = (y * c.1 + x) * 4;
        let pixel = &mut c.0[i..i + 4];
        for k in 0..4 {
            pixel[k] = source[k]
                .saturating_add((u16::from(pixel[k]) * u16::from(255 - source[3]) / 255) as u8);
        }
    }
}
