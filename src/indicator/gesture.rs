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
