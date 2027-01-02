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

fn center(m: Monitor, (x, y, w, h): Rect) -> Option<[u32; 2]> {
    let axis = |p: i32, len: i32, origin: i32, size: i32| {
        let c = p.checked_sub(origin)?.checked_add(len / 2)?;
        (len > 0 && (0..size).contains(&c)).then_some(c as u32)
    };
    Some([
        axis(x, w, m.position.0, m.size.0)?,
        axis(y, h, m.position.1, m.size.1)?,
    ])
}

fn inside_window(m: Monitor, rect: Rect, [x, y, w, h]: [i32; 4]) -> Option<[u32; 2]> {
    let p = center(m, rect)?;
    ((x..x.checked_add(w)?).contains(&(p[0] as i32))
        && (y..y.checked_add(h)?).contains(&(p[1] as i32)))
    .then_some(p)
}

impl Seat {
    pub fn control_point(&self, id: &str, web: bool, bounds: Rect) -> Option<[u32; 2]> {
        let (monitor, rect) = self.focus_marker(id, web, bounds)?;
        inside_window(monitor, rect, self.region(id).ok()?)
    }

    pub fn focus_marker(&self, id: &str, web: bool, bounds: Rect) -> Option<(Monitor, Rect)> {
        let output = primary_monitor(&self.layout).ok()?;
        let (pid, title) = self.details(id).ok()?;
        let Some((x, win)) = discovery::xwayland_focus(pid, &title) else {
            return (!web).then_some((output, bounds));
        };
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

#[test]
fn response_pointer_uses_monitor_relative_center() {
    let m = Monitor {
        position: (-50, 100),
        size: (300, 200),
    };
    assert_eq!(center(m, (-40, 120, 20, 30)), Some([20, 35]));
    for r in [
        (0, 120, 0, 2),
        (-60, 120, 4, 2),
        (250, 120, 2, 2),
        (0, 300, 2, 2),
        (i32::MAX, 120, 2, 2),
    ] {
        assert_eq!(center(m, r), None);
    }
}

#[test]
fn response_native_center_stays_in_selected_window() {
    let m = Monitor {
        position: (0, 0),
        size: (1920, 1080),
    };
    let mapped = map_rect(
        m,
        (0, 0, 2880, 1620),
        (30, 60, 1500, 1470),
        (451, 1361, 300, 60),
    )
    .unwrap();
    assert_eq!(
        inside_window(m, mapped, [20, 40, 1000, 980]),
        Some([401, 927])
    );
    assert_eq!(inside_window(m, mapped, [500, 40, 1000, 980]), None);
}

#[test]
fn human_pointer_scaled_center_must_stay_in_the_selected_window() {
    let output = Monitor {
        position: (1200, 0),
        size: (1000, 800),
    };
    let rect = map_rect(
        output,
        (1800, 0, 1500, 1200),
        (1800, 0, 900, 750),
        (1950, 150, 300, 60),
    )
    .unwrap();
    assert_eq!(
        inside_window(output, rect, [0, 0, 600, 500]),
        Some([200, 120])
    );
    assert_eq!(inside_window(output, rect, [201, 0, 600, 500]), None);
}
