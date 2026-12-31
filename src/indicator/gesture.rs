//! Fixed corner at a confirmed gesture endpoint. Flip at output edges.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Endpoint {
    left: i32,
    top: i32,
    reverse_x: bool,
    reverse_y: bool,
}
impl Endpoint {
    pub fn new(output: crate::portal::Monitor, point: (i32, i32)) -> Option<Self> {
        let axis = |global: i32, origin: i32, span: i32, extent: i32| {
            let local = global.checked_sub(origin)?;
            if !(0..span).contains(&local) {
                return None;
            }
            if local <= span - extent {
                Some((local, false))
            } else if local >= extent - 1 {
                Some((local + 1 - extent, true))
            } else {
                None
            }
        };
        let (left, reverse_x) = axis(point.0, output.position.0, output.size.0, W)?;
        let (top, reverse_y) = axis(point.1, output.position.1, output.size.1, H)?;
        Some(Self {
            left,
            top,
            reverse_x,
            reverse_y,
        })
    }
    pub(super) fn place(&self, layer: &layer::ZwlrLayerSurfaceV1) {
        layer.set_anchor(layer::Anchor::Top | layer::Anchor::Left);
        layer.set_margin(self.top, 0, 0, self.left);
    }
    pub(super) fn draw(&self, label: &str, action: &str) -> Vec<u8> {
        let mut frame = vec![0; (W * H * 4) as usize];
        let width = W as usize;
        let left = if self.reverse_x { 0 } else { 26 };
        card(&mut frame, left, width - 26, label, action);
        let tip = (
            if self.reverse_x { width - 1 } else { 0 },
            if self.reverse_y { H as usize - 1 } else { 0 },
        );
        cursor(
            &mut crate::graphics::Canvas(&mut frame, width),
            label,
            tip,
            (self.reverse_x, self.reverse_y),
        );
        frame
    }
}

#[test]
fn endpoint_stays_on_selected_output() {
    let monitor = crate::portal::Monitor {
        size: (1280, 900),
        position: (1280, 0),
    };
    for (x, y) in [(1280, 0), (2559, 899), (2559, 0), (1280, 899), (1910, 420)] {
        let mark = Endpoint::new(monitor, (x, y)).unwrap();
        assert!((0..=1280 - W).contains(&mark.left));
        assert!((0..=900 - H).contains(&mark.top));
        let frame = mark.draw("Fixture", "click");
        let offset = ((y - mark.top) * W + x - 1280 - mark.left) as usize * 4;
        assert_eq!(frame[offset..offset + 4], color("Fixture"));
    }
    for bad in [(1279, 450), (2560, 450), (1280, -1), (1280, 900)] {
        assert!(Endpoint::new(monitor, bad).is_none());
    }
}

#[test]
fn glide_retargets_from_visible_position_and_expires() {
    let now = std::time::Instant::now();
    let mut g = Glide::default();
    let at = |ms| now + std::time::Duration::from_millis(ms);
    assert_eq!(g.sample((0, 0), now), (0, 0));
    assert_eq!(g.sample((100, 200), now), (0, 0));
    assert_eq!(g.sample((100, 200), at(70)), (50, 100));
    assert_eq!(g.sample((80, 0), at(70)), (50, 100));
    assert_eq!(g.sample((80, 0), at(210)), (80, 0));
    assert_eq!(g.sample((2, 2), at(1100)), (2, 2));
}

use std::time::Instant;
type Point = (i32, i32);
#[derive(Default)]
pub struct Glide(Option<Motion>, Option<(bool, bool)>);
struct Motion {
    from: Point,
    to: Point,
    start: Instant,
    last: Instant,
}

impl Glide {
    // Sample on existing presentation ticks. Dispatch never waits for a frame.
    pub fn sample(&mut self, to: Point, now: Instant) -> Point {
        let Some(m) = self
            .0
            .as_mut()
            .filter(|m| now.duration_since(m.last).as_millis() < 650)
        else {
            self.0 = Some(Motion {
                from: to,
                to,
                start: now,
                last: now,
            });
            return to;
        };
        let t = (now.duration_since(m.start).as_secs_f64() / 0.14).min(1.);
        let ease = t * t * (3. - 2. * t);
        let mix = |a: i32, b: i32| (a as f64 + (b as f64 - a as f64) * ease).round() as i32;
        let p = (mix(m.from.0, m.to.0), mix(m.from.1, m.to.1));
        if to != m.to {
            m.start = now;
            m.from = p;
            m.to = to;
        }
        m.last = now;
        p
    }
}
impl Endpoint {
    pub fn frame(self, g: &mut Glide) -> Self {
        // A flipped layer has a different origin. Do not move its card offscreen.
        let orientation = Some((self.reverse_x, self.reverse_y));
        if g.1 != orientation {
            *g = Glide(None, orientation);
        }
        let (left, top) = g.sample((self.left, self.top), Instant::now());
        Self { left, top, ..self }
    }
    pub fn same_orientation(self, other: Self) -> bool {
        (self.reverse_x, self.reverse_y) == (other.reverse_x, other.reverse_y)
    }
}
impl Badge {
    pub fn reposition(&self, p: Endpoint) -> bool {
        p.place(&self.layer);
        self.surface.commit();
        self.connection.flush().is_ok()
    }
}

#[test]
fn flipped_badge_stays_on_output_in_both_directions() {
    let m = crate::portal::Monitor {
        size: (1280, 900),
        position: (0, 0),
    };
    let mut g = Glide::default();
    for p in [(1279, 899), (0, 0), (1279, 899)] {
        let target = Endpoint::new(m, p).unwrap();
        assert!(target.frame(&mut g) == target);
    }
}
