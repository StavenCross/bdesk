//! Pointer motion only on our own X server. Confirm the focused window,
//! frame hit, window geometry and pointer location before drawing a cue.
use super::{Result, Workspace};
use bdesk::directed::Window;
use serde_json::{Value, json};
use x11rb::{
    connection::Connection,
    protocol::{xproto::ConnectionExt, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
};
const BAD: (&str, &str) = ("refused", "outside_editor");
const LOST: (&str, &str) = ("unknown", "pointer_unverified");

#[derive(Clone, Copy, PartialEq)]
pub struct Point {
    x: i16,
    y: i16,
    pid: u32,
    window: Window,
}
fn target(x: &RustConnection, pid: u32, px: i16, py: i16) -> Option<Point> {
    let root = x.setup().roots[0].root;
    let mut window = Window::workspace_focus(x, pid).ok()?;
    // Follow the hit all the way down. A client embedded inside the
    // focused window can receive the hover instead of the editor.
    // GTK may replace its keyboard proxy after the first click. Bind the
    // pointer to the visible client and still check each child under it.
    let focus_parent = x.query_tree(window.id()).ok()?.reply().ok()?.parent;
    let mut parent = root;
    let mut inside = false;
    for _ in 0..12 {
        let child = x
            .translate_coordinates(root, parent, px, py)
            .ok()?
            .reply()
            .ok()?
            .child;
        if child == 0 {
            return inside.then_some(Point {
                x: px,
                y: py,
                pid,
                window,
            });
        }
        if inside {
            Window::owned(x, child, pid)?;
        } else {
            if child == focus_parent && Window::owned(x, child, pid).is_some() {
                window = Window::client(x, pid, child).ok()?;
            }
            inside = child == window.id();
        }
        parent = child;
    }
    None
}
impl Point {
    pub fn confirmed(&self, x: &RustConnection) -> Option<Value> {
        let pointer = x
            .query_pointer(x.setup().roots[0].root)
            .ok()?
            .reply()
            .ok()?;
        if pointer.root_x != self.x
            || pointer.root_y != self.y
            || target(x, self.pid, self.x, self.y)? != *self
        {
            return None;
        }
        Some(json!({"x":self.x,"y":self.y}))
    }
}
impl Workspace {
    pub fn point(
        &self,
        pid: u32,
        bounds: (i32, i32, i32, i32),
        offset: &str,
        op: &str,
        admit: impl FnOnce() -> Result<super::seat::Flight>,
        seat: &super::seat::Seat,
    ) -> Result<Value> {
        let (button, count) = match op {
            "hover" => (0, 0),
            "click" | "drag" => (1, 1),
            "double-click" => (1, 2),
            "right-click" => (3, 1),
            "scroll-up" => (4, 1),
            "scroll-down" => (5, 1),
            _ => return Err(BAD),
        };
        let coordinate = |value: &str, start: i32, size: i32, limit: i32| {
            let d = value.parse::<i32>().map_err(|_| BAD)?;
            if !(0..size).contains(&d)
                || start < 0
                || start.checked_add(size).is_none_or(|n| n > limit)
            {
                return Err(BAD);
            }
            Ok((start + d) as i16)
        };
        let resolve = |pair: &str| {
            let (dx, dy) = pair.split_once(',').ok_or(BAD)?;
            let px = coordinate(dx, bounds.0, bounds.2, 1920)?;
            let py = coordinate(dy, bounds.1, bounds.3, 1080)?;
            target(&self.x, pid, px, py).ok_or(("refused", "wrong_window"))
        };
        let (p, end) = if op == "drag" {
            let (a, b) = offset.split_once(':').ok_or(BAD)?;
            let (a, b) = (resolve(a)?, resolve(b)?);
            if a.window != b.window {
                return Err(("refused", "wrong_window"));
            }
            (a, Some(b))
        } else {
            (resolve(offset)?, None)
        };
        let _flight = admit()?;
        let send = |kind, detail, point: Point| {
            self.x
                .xtest_fake_input(
                    kind,
                    detail,
                    0,
                    self.x.setup().roots[0].root,
                    point.x,
                    point.y,
                    0,
                )
                .map_err(|_| LOST)?
                .check()
                .map_err(|_| LOST)
        };
        send(6, 0, p)?;
        let pos = p.confirmed(&self.x).ok_or(LOST)?;
        // Only this workspace's private X server receives pointer events.
        // A popup from the first click must never receive the second.
        for index in 0..count {
            if index > 0 {
                p.confirmed(&self.x).ok_or(LOST)?;
            }
            if !matches!(seat.get()?.control, bdesk::checkout::Control::Agent { .. }) {
                return Err(LOST);
            }
            // Always attempt release, including after an uncertain motion.
            let result = send(4, button, p).and_then(|()| {
                if let Some(to) = end {
                    if target(&self.x, pid, to.x, to.y) != Some(to)
                        || !seat.get().is_ok_and(|s| {
                            matches!(s.control, bdesk::checkout::Control::Agent { .. })
                        })
                    {
                        return Err(LOST);
                    }
                    send(6, 0, to)?;
                }
                Ok(())
            });
            result.and(send(5, button, p))?;
        }
        let mut state = seat.get().map_err(|_| LOST)?;
        if matches!(state.control, bdesk::checkout::Control::Agent { .. }) {
            state.pointer = Some(Cue::new(Kind::Pointer(end.unwrap_or(p))))
        }
        if button == 0 {
            Ok(pos)
        } else {
            Ok(json!({"dispatched":true,"observation_required":true}))
        }
    }
}

// A cue is presentation only. Focus never moves the X pointer. Root
// gestures can land outside a client, including on the window manager.
#[derive(Clone, Copy, PartialEq)]
pub struct Cue {
    at: std::time::Instant,
    kind: Kind,
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Pointer(Point),
    Desktop([u32; 2]),
    Focus(Point),
}
impl Cue {
    fn new(kind: Kind) -> Self {
        Self {
            at: std::time::Instant::now(),
            kind,
        }
    }
    pub fn renew_focus(&mut self, pid: u32) {
        if !self.expired() && matches!(self.kind, Kind::Focus(p) if p.pid == pid) {
            self.at = std::time::Instant::now();
        }
    }
    pub fn expired(self) -> bool {
        self.at.elapsed() >= bdesk::indicator::CURSOR_HOLD
    }
    pub fn confirmed(self, x: &RustConnection) -> Option<Value> {
        match self.kind {
            Kind::Pointer(p) => p.confirmed(x),
            Kind::Desktop([px, py]) => {
                let pos = x
                    .query_pointer(x.setup().roots[0].root)
                    .ok()?
                    .reply()
                    .ok()?;
                (pos.root_x as u32 == px && pos.root_y as u32 == py).then(|| json!({"x":px,"y":py}))
            }
            Kind::Focus(p) => (target(x, p.pid, p.x, p.y)? == p).then(|| json!({"x":p.x,"y":p.y})),
        }
    }
}
impl super::seat::Seat {
    fn show(&self, cue: Option<Cue>) {
        if let Ok(mut s) = self.get()
            && matches!(s.control, bdesk::checkout::Control::Agent { .. })
        {
            s.pointer = cue;
        }
    }
    pub fn desktop_point(&self, xy: [u32; 2]) {
        self.show(Some(Cue::new(Kind::Desktop(xy))));
    }
    pub fn private_focus(&self, ws: &Workspace, pid: u32, bounds: Option<(i32, i32, i32, i32)>) {
        let cue = bounds.and_then(|(x, y, w, h)| {
            if w <= 0 || h <= 0 {
                return None;
            }
            let mid = y.checked_add(h / 2)?;
            if !(0..1920).contains(&x) || !(0..1080).contains(&mid) {
                return None;
            }
            let hit = target(&ws.x, pid, x as i16, mid as i16)?;
            Some(Cue::new(Kind::Focus(hit)))
        });
        self.show(cue);
    }
}

#[test]
fn desktop_cue_expires_after_five_seconds() {
    let mut cue = Cue::new(Kind::Desktop([20, 30]));
    cue.at -= std::time::Duration::from_secs(4);
    assert!(!cue.expired());
    cue.at -= std::time::Duration::from_secs(1);
    assert!(cue.expired());
}
