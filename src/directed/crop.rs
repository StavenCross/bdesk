//! Explicit small visual fallback. Always address the owned client drawable,
//! never the root. Bounds come from the selected editor or application window.
use super::*;
const BAD: &str = "outside_observed_region";
const COVERED: &str = "region_covered";
const IMAGE: &str = "image_unavailable";
struct Region {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Region {
    fn new((left, top, width, height): (i32, i32, i32, i32), spec: &str) -> Check<Self> {
        let parts: Vec<_> = spec.split(',').collect();
        let [dx, dy, w, h] = parts.as_slice() else {
            return Err(BAD);
        };
        let number = |s: &str| s.parse::<u16>().map(i32::from).map_err(|_| BAD);
        let (dx, dy, w, h) = (number(dx)?, number(dy)?, number(w)?, number(h)?);
        if !(1..=512).contains(&w)
            || !(1..=384).contains(&h)
            || dx + w > width
            || dy + h > height
            || left < 0
            || top < 0
            || left > 1920
            || top > 1080
        {
            return Err(BAD);
        }
        Ok(Self {
            x: left + dx,
            y: top + dy,
            w,
            h,
        })
    }
    fn overlaps(&self, g: GetGeometryReply, pos: TranslateCoordinatesReply) -> bool {
        let (x, y, b) = (
            i32::from(pos.dst_x),
            i32::from(pos.dst_y),
            i32::from(g.border_width),
        );
        self.x < x + i32::from(g.width) + b
            && self.x + self.w > x - b
            && self.y < y + i32::from(g.height) + b
            && self.y + self.h > y - b
    }
}
impl Window {
    fn uncovered(&self, x: &RustConnection, area: &Region) -> Check<()> {
        if Self::client(x, self.pid, self.id)? != *self {
            return Err(CHANGED);
        }
        // A foreign embedded child appears in GetImage on its parent too.
        let mut descendants = vec![self.id];
        let mut remaining = 128;
        while let Some(id) = descendants.pop() {
            let children = x
                .query_tree(id)
                .map_err(|_| CHANGED)?
                .reply()
                .map_err(|_| CHANGED)?
                .children;
            if children.len() > remaining {
                return Err(COVERED);
            }
            remaining -= children.len();
            for child in children {
                Self::owned(x, child, self.pid).ok_or(COVERED)?;
                descendants.push(child);
            }
        }
        let mut node = self.id;
        for _ in 0..6 {
            let parent = x
                .query_tree(node)
                .map_err(|_| CHANGED)?
                .reply()
                .map_err(|_| CHANGED)?
                .parent;
            let siblings = x
                .query_tree(parent)
                .map_err(|_| CHANGED)?
                .reply()
                .map_err(|_| CHANGED)?
                .children;
            let i = siblings.iter().position(|w| *w == node).ok_or(CHANGED)?;
            for &other in &siblings[i + 1..] {
                let a = x
                    .get_window_attributes(other)
                    .map_err(|_| CHANGED)?
                    .reply()
                    .map_err(|_| CHANGED)?;
                if a.map_state != MapState::VIEWABLE || a.class == WindowClass::INPUT_ONLY {
                    continue;
                }
                let g = x
                    .get_geometry(other)
                    .map_err(|_| CHANGED)?
                    .reply()
                    .map_err(|_| CHANGED)?;
                let pos = x
                    .translate_coordinates(other, self.root, 0, 0)
                    .map_err(|_| CHANGED)?
                    .reply()
                    .map_err(|_| CHANGED)?;
                if area.overlaps(g, pos) {
                    return Err(COVERED);
                }
            }
            if parent == self.root {
                return Ok(());
            }
            node = parent;
        }
        Err(CHANGED)
    }
    pub fn crop(
        &self,
        x: &RustConnection,
        bounds: (i32, i32, i32, i32),
        spec: &str,
    ) -> Check<Vec<u8>> {
        let area = Region::new(bounds, spec)?;
        let local_x = area.x - i32::from(self.left);
        let local_y = area.y - i32::from(self.top);
        if local_x < 0
            || local_y < 0
            || local_x + area.w > i32::from(self.width)
            || local_y + area.h > i32::from(self.height)
            || area.x + area.w > 1920
            || area.y + area.h > 1080
        {
            return Err(BAD);
        }
        self.uncovered(x, &area)?;
        let reply = x
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.id,
                local_x as i16,
                local_y as i16,
                area.w as u16,
                area.h as u16,
                u32::MAX,
            )
            .map_err(|_| IMAGE)?
            .reply()
            .map_err(|_| IMAGE)?;
        self.uncovered(x, &area)?;
        if reply.depth != 24 || reply.data.len() != (area.w * area.h * 4) as usize {
            return Err(IMAGE);
        }
        let rgb = reply
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect::<Vec<_>>();
        let mut bytes = vec![];
        let mut encoder = png::Encoder::new(&mut bytes, area.w as u32, area.h as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().map_err(|_| IMAGE)?;
        writer.write_image_data(&rgb).map_err(|_| IMAGE)?;
        writer.finish().map_err(|_| IMAGE)?;
        Ok(bytes)
    }
}
