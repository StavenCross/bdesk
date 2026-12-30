//! Map image pixel centres to the original region using each axis independently.
#[derive(Clone, Copy)]
pub struct Geometry {
    pub rect: [u32; 4],
    pub size: [u32; 2],
}
impl Geometry {
    pub fn new(rect: [u32; 4], native: bool) -> Option<Self> {
        let [x, y, w, h] = rect;
        if w == 0 || h == 0 || x.checked_add(w)? > 8192 || y.checked_add(h)? > 8192 {
            return None;
        }
        let width = if native { w } else { w.min(1280) };
        let height = ((h * width + w / 2) / w).max(1);
        Some(Self {
            rect,
            size: [width, height],
        })
    }
    pub fn pixel(&self, x: u32, y: u32) -> [u32; 2] {
        let [left, top, w, h] = self.rect;
        [
            left + (2 * x + 1) * w / (2 * self.size[0]),
            top + (2 * y + 1) * h / (2 * self.size[1]),
        ]
    }
    pub fn map(&self, text: &str) -> Option<[u32; 2]> {
        let (x, y) = text.split_once(',')?;
        let (x, y) = (x.parse::<u32>().ok()?, y.parse::<u32>().ok()?);
        (x < self.size[0] && y < self.size[1]).then(|| self.pixel(x, y))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_and_fractional_mapping() {
        let image = Geometry::new([27, 50, 1920, 1080], false).unwrap();
        assert_eq!(image.size, [1280, 720]);
        assert_eq!(image.map("640,360"), Some([987, 590]));
        assert!(image.map("1280,0").is_none());
        assert_eq!(
            Geometry::new([4, 9, 1600, 8], true).unwrap().map("11,7"),
            Some([15, 16])
        );
        assert!(Geometry::new([0, 0, 0, 100], false).is_none());
    }
}
