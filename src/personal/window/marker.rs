//! Map accessibility coordinates into the indicator's logical output.
use super::*;
type Rect = (i32, i32, i32, i32);
#[test]
fn marker_uses_the_observed_xwayland_scale() {
    let output = bdesk::portal::Monitor {
        position: (0, 0),
        size: (1920, 1080),
    };
    let client = (30, 60, 1500, 1470);
    let editor = (451, 1361, 300, 60);
    assert_eq!(
        map_rect(output, (0, 0, 2880, 1620), client, editor),
        Some((301, 907, 200, 40))
    );
    assert_eq!(map_rect(output, (0, 0, 2880, 1200), client, editor), None);
    assert_eq!(
        map_rect(output, (2880, 0, 2880, 1620), client, editor),
        None
    );
    assert_eq!(
        map_rect(output, (0, 0, 2880, 1620), client, (2200, 1361, 20, 20)),
        None
    );
    assert_eq!(
        map_rect(output, (0, 0, 1920, 1080), client, (100, 100, 100, 100)),
        Some((100, 100, 100, 100))
    );
}

use bdesk::portal::Monitor;
use x11rb::{connection::Connection as _, protocol::randr::ConnectionExt as _};

fn map_rect(
    output: Monitor,
    (ox, oy, ow, oh): Rect,
    (cx, cy, cw, ch): Rect,
    (x, y, w, h): Rect,
) -> Option<Rect> {
    let scale = f64::from(ow) / f64::from(output.size.0);
    let logical = |n: i32| (f64::from(n) / scale).round() as i32;
    if !(1.0..=4.0).contains(&scale)
        || logical(oh) != output.size.1
        || (logical(ox), logical(oy)) != output.position
        || x < cx
        || y < cy
        || x.checked_add(w)? > cx.checked_add(cw)?
        || y.checked_add(h)? > cy.checked_add(ch)?
    {
        return None;
    }
    Some((logical(x), logical(y), logical(w), logical(h)))
}

impl Seat {
    pub fn focus_marker(&self, id: &str, web: bool, bounds: Rect) -> Option<(Monitor, Rect)> {
        let output = primary_monitor(&self.layout).ok()?;
        if !web {
            return Some((output, bounds));
        }
        let (pid, title) = self.details(id).ok()?;
        let (x, win) = discovery::xwayland_focus(pid, &title)?;
        let root = x.setup().roots.first()?.root;
        let monitors = x
            .randr_get_monitors(root, true)
            .ok()?
            .reply()
            .ok()?
            .monitors;
        let m = monitors.iter().find(|m| m.primary || monitors.len() == 1)?;
        let screen = (m.x.into(), m.y.into(), m.width.into(), m.height.into());
        Some((output, map_rect(output, screen, win.bounds(), bounds)?))
    }
}
