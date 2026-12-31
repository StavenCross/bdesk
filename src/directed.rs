//! Window-addressed events for focused child applications. Never target a
//! root, use propagation, move the system pointer or alter global key state.
mod crop;
use x11rb::{
    protocol::{
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::RustConnection,
};
type Check<T> = Result<T, &'static str>;
const CHANGED: &str = "foreground_changed";
const LOST: &str = "event_unverified";

#[derive(Clone, Copy, PartialEq)]
pub struct Window {
    pid: u32,
    id: u32,
    root: u32,
    left: i16,
    top: i16,
    width: u16,
    height: u16,
}
impl Window {
    // Qt accessibility reports logical coordinates even when XWayland
    // scales its root. Verify a common scale before addressing this child.
    pub fn qt_point(&self, frame: (i32, i32, i32, i32), point: (i32, i32)) -> Check<(i32, i32)> {
        let (x, y, w, h) = frame;
        if !(1..=65535).contains(&w) || !(1..=65535).contains(&h) {
            return Err(CHANGED);
        }
        let scale = f64::from(self.width) / f64::from(w);
        if !(1.0..=4.0).contains(&scale)
            || (scale * f64::from(h) - f64::from(self.height)).abs() > 1.0
        {
            return Err(CHANGED);
        }
        let map = |p: i32, origin: i32, span: i32, actual: i16| {
            if (scale * f64::from(origin) - f64::from(actual)).abs() > 1.0 {
                return Err(CHANGED);
            }
            let local = p
                .checked_sub(origin)
                .filter(|v| (0..span).contains(v))
                .ok_or(CHANGED)?;
            Ok(i32::from(actual) + (scale * f64::from(local)).round() as i32)
        };
        Ok((
            map(point.0, x, w, self.left)?,
            map(point.1, y, h, self.top)?,
        ))
    }
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn owned(x: &RustConnection, id: u32, pid: u32) -> Option<()> {
        (Self::client_pid(x, id)? == pid).then_some(())
    }
    pub fn client_pid(x: &RustConnection, id: u32) -> Option<u32> {
        let mask = ClientIdMask::LOCAL_CLIENT_PID;
        let clients = x
            .res_query_client_ids(&[ClientIdSpec { client: id, mask }])
            .ok()?
            .reply()
            .ok()?
            .ids;
        if clients.len() != 1 || clients[0].spec.mask != mask || clients[0].value.len() != 1 {
            return None;
        }
        clients[0].value.first().copied().filter(|pid| *pid > 0)
    }
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        (
            self.left.into(),
            self.top.into(),
            self.width.into(),
            self.height.into(),
        )
    }
    pub fn focused(x: &RustConnection, pid: u32) -> Check<Self> {
        Self::lookup(x, pid, None)
    }
    // The visible client may hold keyboard focus inside a GTK child.
    pub fn client(x: &RustConnection, pid: u32, id: u32) -> Check<Self> {
        Self::lookup(x, pid, Some(id))
    }
    fn lookup(x: &RustConnection, pid: u32, client: Option<u32>) -> Check<Self> {
        let query = || {
            // XRes supplies the client PID independently of window properties.
            let id = x.get_input_focus().ok()?.reply().ok()?.focus;
            if id < 2 {
                return None;
            }
            Self::owned(x, id, pid)?;
            let info = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let parent = info
                .rsplit_once(')')?
                .1
                .split_whitespace()
                .nth(1)?
                .parse::<u32>()
                .ok()?;
            if parent != std::process::id() {
                return None;
            }
            let id = if let Some(client) = client
                && client != id
            {
                if x.query_tree(id).ok()?.reply().ok()?.parent != client {
                    return None;
                }
                Self::owned(x, client, pid)?;
                client
            } else {
                id
            };
            let g = x.get_geometry(id).ok()?.reply().ok()?;
            let root = g.root;
            if id == root
                || x.get_window_attributes(id).ok()?.reply().ok()?.map_state != MapState::VIEWABLE
            {
                return None;
            }
            let pos = x.translate_coordinates(id, root, 0, 0).ok()?.reply().ok()?;
            Some(Self {
                pid,
                id,
                root,
                left: pos.dst_x,
                top: pos.dst_y,
                width: g.width,
                height: g.height,
            })
        };
        query().ok_or(CHANGED)
    }
    fn event(
        &self,
        kind: u8,
        detail: u8,
        state: u16,
        (px, py): (i32, i32),
    ) -> Check<KeyPressEvent> {
        let local = |p: i32, start: i16, size: u16| {
            p.checked_sub(start.into())
                .filter(|v| *v >= 0 && *v < i32::from(size))
                .and_then(|v| i16::try_from(v).ok())
                .ok_or("outside_window")
        };
        Ok(KeyPressEvent {
            response_type: kind,
            detail,
            state: state.into(),
            root: self.root,
            event: self.id,
            same_screen: true,
            root_x: i16::try_from(px).map_err(|_| "outside_window")?,
            root_y: i16::try_from(py).map_err(|_| "outside_window")?,
            event_x: local(px, self.left, self.width)?,
            event_y: local(py, self.top, self.height)?,
            ..Default::default()
        })
    }
    fn send(
        &self,
        x: &RustConnection,
        events: &[KeyPressEvent],
        before: impl FnOnce() -> Check<()>,
    ) -> Check<()> {
        if *self != Self::focused(x, self.pid)? {
            return Err(CHANGED);
        }
        // One short gesture, including release. Submit release before waiting
        // for a server reply. No button stays held between operations.
        // Revoke even if the keyboard mapping or final focus queries stalled.
        before()?;
        let mut checks = vec![];
        for e in events {
            checks.push(
                x.send_event(false, self.id, EventMask::NO_EVENT, *e)
                    .map_err(|_| LOST)?,
            );
        }
        for c in checks {
            c.check().map_err(|_| LOST)?;
        }
        Ok(())
    }
    pub fn key(
        &self,
        x: &RustConnection,
        letter: u8,
        before: impl FnOnce() -> Check<()>,
    ) -> Check<()> {
        if !letter.is_ascii_lowercase() {
            return Err("invalid_letter");
        }
        let key = keycodes(x, &[letter.into()])?[0];
        let start = (self.left.into(), self.top.into());
        self.send(
            x,
            &[
                self.event(KEY_PRESS_EVENT, key, 0, start)?,
                self.event(KEY_RELEASE_EVENT, key, 0, start)?,
            ],
            before,
        )
    }
    fn hover_event(&self, point: (i32, i32)) -> Check<KeyPressEvent> {
        self.event(MOTION_NOTIFY_EVENT, 0, 0, point)
    }
    // Only the selected child receives motion. Never warp the seat pointer.
    pub fn hover(
        &self,
        x: &RustConnection,
        point: (i32, i32),
        before: impl FnOnce() -> Check<()>,
    ) -> Check<()> {
        self.send(x, &[self.hover_event(point)?], before)
    }
    pub fn gesture(
        &self,
        x: &RustConnection,
        start: (i32, i32),
        end: Option<(i32, i32)>,
        before: impl FnOnce() -> Check<()>,
    ) -> Check<()> {
        let mut events = vec![self.event(BUTTON_PRESS_EVENT, 1, 0, start)?];
        let held = u16::from(KeyButMask::BUTTON1);
        if let Some(end) = end {
            events.push(self.event(MOTION_NOTIFY_EVENT, 0, held, end)?)
        }
        events.push(self.event(BUTTON_RELEASE_EVENT, 1, held, end.unwrap_or(start))?);
        self.send(x, &events, before)
    }
}

/// Resolve an entire chord against one snapshot of the display's base layout.
pub fn keycodes(x: &RustConnection, symbols: &[u32]) -> Check<Vec<u8>> {
    use x11rb::connection::Connection;
    let min = x.setup().min_keycode;
    let count = x.setup().max_keycode - min + 1;
    let map = x
        .get_keyboard_mapping(min, count)
        .map_err(|_| CHANGED)?
        .reply()
        .map_err(|_| CHANGED)?;
    if map.keysyms_per_keycode == 0 {
        return Err("no_mapping");
    }
    symbols
        .iter()
        .map(|symbol| {
            map.keysyms
                .chunks_exact(map.keysyms_per_keycode as usize)
                .position(|keys| keys[0] == *symbol)
                .map(|index| min + index as u8)
                .ok_or("no_mapping")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qt_fractional_coordinates() {
        let window = Window {
            pid: 1,
            id: 2,
            root: 3,
            left: 3360,
            top: 719,
            width: 960,
            height: 720,
        };
        let frame = (2240, 479, 640, 480);
        let point = (2300, 559);
        let mapped = window.qt_point(frame, point).unwrap();
        assert_eq!(mapped, (3450, 839));
        let motion = window.hover_event(mapped).unwrap();
        assert_eq!(motion.response_type, MOTION_NOTIFY_EVENT);
        assert_eq!(motion.event, window.id);
        assert_eq!((motion.event_x, motion.event_y), (90, 120));
        assert_eq!((motion.detail, u16::from(motion.state)), (0, 0));
        assert!(window.hover_event((3359, 839)).is_err());
        assert!(window.event(BUTTON_PRESS_EVENT, 1, 0, mapped).is_ok());
        assert!(window.qt_point((2240, 479, 640, 400), point).is_err());
        assert!(window.qt_point((2200, 479, 640, 480), point).is_err());
        assert!(window.qt_point(frame, (2880, 559)).is_err());
        assert!(window.qt_point(frame, (i32::MIN, 559)).is_err());
    }
}
