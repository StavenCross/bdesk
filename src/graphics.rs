//! All text is local status, never page content. Rasterize once per glyph.
use fontdue::{Font, FontSettings, Metrics};
use std::{cell::RefCell, collections::HashMap, sync::OnceLock};
pub type Color = [u8; 4];
pub const INK: Color = [249, 246, 242, 0];
pub const MUTED: Color = [187, 173, 163, 0];
pub const DARK: Color = [34, 26, 23, 0];
pub const ACCENT: Color = [185, 223, 95, 0];
pub const RED: Color = [140, 132, 255, 0];
pub struct Canvas<'a>(pub &'a mut [u8], pub usize);
type Cache = HashMap<(char, u8), (Metrics, Vec<u8>)>;
thread_local! { static GLYPHS: RefCell<Cache>=RefCell::new(HashMap::new()); }
fn font() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        [
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
        .iter()
        .find_map(|p| Font::from_bytes(std::fs::read(p).ok()?, FontSettings::default()).ok())
    })
    .as_ref()
}
impl Canvas<'_> {
    pub fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Color) {
        for row in self.0.chunks_exact_mut(self.1 * 4).skip(y).take(h) {
            for p in row.as_chunks_mut::<4>().0.iter_mut().skip(x).take(w) {
                *p = color
            }
        }
    }
    pub fn pill(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, color: Color) {
        for i in 0..h {
            let d = r.saturating_sub(i.min(h - 1 - i) + 1);
            let inset = r - (r * r - d * d).isqrt();
            self.rect(x + inset, y + i, w.saturating_sub(2 * inset), 1, color);
        }
    }
    pub fn text(&mut self, mut x: usize, y: usize, s: &str, size: u8, color: Color, limit: usize) {
        let Some(font) = font() else {
            for c in s.chars() {
                if x + 8 > limit {
                    break;
                }
                if let Some(bits) = font8x8::UnicodeFonts::get(&font8x8::BASIC_FONTS, c) {
                    for (i, row) in bits.iter().enumerate() {
                        for j in 0..8 {
                            if row & (1 << j) != 0 {
                                self.rect(x + j, y + i, 1, 1, color)
                            }
                        }
                    }
                }
                x += 8;
            }
            return;
        };
        GLYPHS.with_borrow_mut(|cache| {
            for ch in s.chars() {
                let (m, b) = cache
                    .entry((ch, size))
                    .or_insert_with(|| font.rasterize(ch, size as f32));
                if x + m.width + 2 > limit.min(self.1) {
                    break;
                }
                let left = x.saturating_add_signed(m.xmin as isize);
                let top = (y + size as usize)
                    .saturating_sub(m.height)
                    .saturating_add_signed(-m.ymin as isize);
                for j in 0..m.height {
                    for i in 0..m.width {
                        let a = b[j * m.width + i] as u32;
                        let at = ((top + j) * self.1 + left + i) * 4;
                        if let Some(pixel) = self.0.get_mut(at..at + 3) {
                            for k in 0..3 {
                                pixel[k] = ((color[k] as u32 * a + pixel[k] as u32 * (255 - a))
                                    / 255) as u8;
                            }
                        }
                    }
                }
                x += m.advance_width.round() as usize;
            }
        })
    }
}
