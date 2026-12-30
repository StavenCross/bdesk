//! Use the same alpha-correct icon for the X window and the in-app header.
use super::graphics::Canvas;
use std::{io::Cursor, sync::OnceLock};

const SMALL: usize = 32;
const PNG: &[u8] = include_bytes!("../../assets/bdesk.png");

// _NET_WM_ICON is a sequence of width, height, then straight-alpha ARGB words.
// Average the source footprint once per size, weighting colors by opacity.
pub(super) fn icons() -> &'static [u32] {
    static ICONS: OnceLock<Vec<u32>> = OnceLock::new();
    ICONS.get_or_init(|| {
        let mut reader = png::Decoder::new(Cursor::new(PNG))
            .read_info()
            .expect("embedded Bdesk icon");
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).expect("Bdesk icon pixels");
        assert_eq!(
            (info.color_type, info.bit_depth),
            (png::ColorType::Rgba, png::BitDepth::Eight)
        );
        let side = info.width as usize;
        assert_eq!(info.width, info.height);
        let mut words = Vec::new();
        for size in [SMALL, 128] {
            words.extend([size as u32; 2]);
            let span = |i: usize| i * side / size..(i + 1) * side / size;
            for y in 0..size {
                for x in 0..size {
                    let mut rgb = [0u32; 3];
                    let mut alpha = 0;
                    for row in span(y) {
                        for col in span(x) {
                            let i = (row * side + col) * 4;
                            let a = u32::from(rgba[i + 3]);
                            alpha += a;
                            for k in 0..3 {
                                rgb[k] += u32::from(rgba[i + k]) * a;
                            }
                        }
                    }
                    let count = (span(y).len() * span(x).len()) as u32;
                    words.push(
                        rgb.into_iter()
                            .fold(alpha / count, |word, c| (word << 8) | (c / alpha.max(1))),
                    );
                }
            }
        }
        words
    })
}

pub(super) fn header(canvas: &mut Canvas<'_>, middle: usize) {
    let pixels = &icons()[2..2 + SMALL * SMALL];
    for (row, source) in pixels.as_chunks::<SMALL>().0.iter().enumerate() {
        let start = ((middle - SMALL / 2 + row) * canvas.1 + 10) * 4;
        for (dest, pixel) in canvas.0[start..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(source)
        {
            let [b, g, r, a] = pixel.to_le_bytes();
            let a = u16::from(a);
            for (d, s) in dest.iter_mut().zip([b, g, r]) {
                *d = ((u16::from(s) * a + u16::from(*d) * (255 - a) + 127) / 255) as u8;
            }
        }
    }
}
