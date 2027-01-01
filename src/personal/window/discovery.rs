//! A KWin window ID is a location, never an input grant. Resolve it again
//! before using an accessibility reference from the selected process.
use super::*;
// Some Electron frames omit AT-SPI ACTIVE. Only accept the same visible
// web surface if XWayland independently confirms focus, owner and title.
pub(super) fn xwayland_focus(
    pid: u32,
    title: &str,
) -> Option<(
    x11rb::rust_connection::RustConnection,
    bdesk::directed::Window,
)> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let (x, _) = x11rb::connect(None).ok()?;
    let win = bdesk::directed::Window::workspace_focus(&x, pid).ok()?;
    let name = x
        .intern_atom(true, b"_NET_WM_NAME")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let prop = x
        .get_property(false, win.id(), name, AtomEnum::ANY, 0, 4096)
        .ok()?
        .reply()
        .ok()?;
    (prop.bytes_after == 0 && prop.value == title.as_bytes()).then_some((x, win))
}

fn window_class(info: &Props) -> Option<&str> {
    info.get("resourceClass")
        .and_then(|v| <&str>::try_from(v).ok())
}
fn map_id(info: &Props) -> Option<String> {
    info.get("desktopFile")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::to_owned)
}
type SurfaceInfo = ((u32, bool), Option<(u32, String)>);
struct WindowInfo {
    pid: u32,
    caption: String,
    minimized: bool,
    class: Option<String>,
    desktop_id: Option<String>,
}
impl Seat {
    pub(super) fn details(&self, id: &str) -> Check<(u32, String)> {
        let WindowInfo {
            pid,
            caption,
            minimized,
            ..
        } = self.primary_window(id)?;
        if minimized {
            return Err("unsafe_window");
        }
        Ok((pid, caption))
    }

    // Discovery and explicit activation also need minimized windows. All
    // accessibility and directed input still go through visible details.
    fn primary_window(&self, id: &str) -> Check<WindowInfo> {
        let info: Props = Proxy::new(&self.bus, "org.kde.KWin", "/KWin", "org.kde.KWin")
            .map_err(|_| "kwin")?
            .call("getWindowInfo", &(id,))
            .map_err(|_| "window")?;
        let coord =
            |key: &str| f64::try_from(info.get(key).ok_or("geometry")?).map_err(|_| "coord");
        let minimized = info
            .get("minimized")
            .and_then(|p| bool::try_from(p).ok())
            .ok_or("unsafe_window")?;
        if !contains(
            &self.layout[0],
            [coord("x")?, coord("y")?, coord("width")?, coord("height")?],
        ) {
            return Err("unsafe_window");
        }
        let pid = info
            .get("pid")
            .and_then(|p| i32::try_from(p).ok())
            .filter(|p| *p > 0)
            .ok_or("unsafe_window")?;
        let caption = info
            .get("caption")
            .and_then(|p| <&str>::try_from(p).ok())
            .ok_or("unsafe_window")?;
        Ok(WindowInfo {
            pid: pid as u32,
            caption: caption.to_owned(),
            minimized,
            class: window_class(&info).map(str::to_owned),
            desktop_id: map_id(&info),
        })
    }

    // Return a visible screen rectangle relative to the checked primary.
    pub fn region(&self, id: &str) -> Check<[i32; 4]> {
        self.details(id)?;
        let monitor = self.monitor()?;
        let info: Props = Proxy::new(&self.bus, "org.kde.KWin", "/KWin", "org.kde.KWin")
            .map_err(|_| "kwin")?
            .call("getWindowInfo", &(id,))
            .map_err(|_| "window")?;
        let coord = |key: &str| {
            f64::try_from(info.get(key).ok_or("geometry")?)
                .map(|n| n as i32)
                .map_err(|_| "coord")
        };
        Ok([
            coord("x")? - monitor.position.0,
            coord("y")? - monitor.position.1,
            coord("width")?,
            coord("height")?,
        ])
    }

    pub fn find(&self, query: &str) -> Check<Value> {
        if query.trim().is_empty() || query.len() > 100 || query.chars().any(char::is_control) {
            return Err("invalid_query");
        }
        let mut windows = Vec::new();
        let hits = self.matches(query)?;
        let mut truncated = hits.len() > 32;
        for hit in hits.iter().take(32) {
            let Some(id) = hit.0.strip_prefix("0_") else {
                continue;
            };
            let Ok(WindowInfo {
                caption,
                minimized,
                class,
                ..
            }) = self.primary_window(id)
            else {
                continue;
            };
            if windows.len() == 10 {
                truncated = true;
                break;
            }
            windows.push(json!({"ref":id,"window_class":class,"minimized":minimized,"title":caption.chars().take(100).collect::<String>()}));
        }
        self.check()?;
        Ok(json!({"windows":windows,"truncated":truncated}))
    }

    /// Only invoke the switch-window action returned by this compositor.
    pub fn focus(&self, id: &str, ready: impl FnOnce() -> Check<()>) -> Check<()> {
        let WindowInfo { caption, .. } = self
            .primary_window(id)
            .map_err(|_| "application_unavailable")?;
        let action = format!("0_{id}");
        if caption.is_empty() || !self.matches(&caption)?.iter().any(|h| h.0 == action) {
            return Err("application_unavailable");
        }
        let runner = self.runner()?;
        self.monitor()?;
        ready()?;
        runner
            .call("Run", &(action, ""))
            .map_err(|_| "focus_unverified")
    }

    // The initial active() call has already resolved the document. Keep
    // checking its exact window without walking the web tree for each key.
    pub fn recheck_keyboard(&self, desktop: &bdesk::accessibility::Desktop, id: &str) -> Check<()> {
        match self.surface(desktop, id, false) {
            Err("active_window_required") => {
                let (pid, caption) = self.details(id)?;
                xwayland_focus(pid, &caption).ok_or("active_window_required")?;
                Ok(())
            }
            result => result.map(|_| ()),
        }
    }

    pub fn active(
        &self,
        desktop: &bdesk::accessibility::Desktop,
        id: &str,
    ) -> Check<Option<(u32, bdesk::accessibility::Control)>> {
        match self.surface(desktop, id, false) {
            Err("active_window_required") => {
                let surface = self.surface(desktop, id, true)?;
                let controls = desktop.web_controls(surface.0, surface.1)?;
                require_document(!controls.is_empty())?;
                let (pid, caption) = self.details(id)?;
                xwayland_focus(pid, &caption).ok_or("active_window_required")?;
                let mut focused = controls.into_iter().filter(|c| c.focused);
                let first = focused.next();
                Ok(first
                    .filter(|_| focused.next().is_none())
                    .map(|c| (surface.0, c)))
            }
            other => other.map(|_| None),
        }
    }
    pub fn surface(
        &self,
        desktop: &bdesk::accessibility::Desktop,
        id: &str,
        web: bool,
    ) -> Check<(u32, bool)> {
        self.surface_info(desktop, id, web).map(|(pair, _)| pair)
    }
    pub fn surface_info(
        &self,
        desktop: &bdesk::accessibility::Desktop,
        id: &str,
        web: bool,
    ) -> Check<SurfaceInfo> {
        let WindowInfo {
            pid,
            caption,
            minimized,
            desktop_id,
            ..
        } = self.primary_window(id)?;
        if minimized {
            return Err("unsafe_window");
        }
        let peer = desktop.surface_peer(pid)?;
        let (name, dialog) = desktop.active_surface(peer, web)?;
        // KWin collapses spaces that Qt exposes around the modified marker.
        // Compare the complete title, and still require the same process and ID.
        if name.trim().is_empty()
            || !caption.split_whitespace().eq(name.split_whitespace())
            || self.window(pid, &caption)? != id
        {
            return Err("application_not_focused");
        }
        Ok(((peer, dialog), desktop_id.map(|name| (pid, name))))
    }
}

#[test]
#[ignore = "read-only check of an explicitly selected Human Desktop window"]
fn selected_web_window() {
    let id = std::env::var("BDESK_TEST_WINDOW_ID").unwrap();
    let seat = Seat::connect(zbus::blocking::Connection::session().unwrap()).unwrap();
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    let (peer, dialog) = seat.surface(&desktop, &id, true).unwrap();
    let rows = desktop.web_controls(peer, dialog).unwrap();
    assert!(!rows.is_empty());
    assert_eq!(seat.surface(&desktop, &id, true), Ok((peer, dialog)));
    assert!(seat.surface(&desktop, "invalid-window", true).is_err());
}

#[test]
fn report_application_class_independently_of_caption() {
    let mut info = Props::new();
    info.insert(
        "caption".into(),
        zbus::zvariant::Str::from("Discord").into(),
    );
    assert_eq!(window_class(&info), None);
    info.insert(
        "resourceClass".into(),
        zbus::zvariant::Str::from("browser").into(),
    );
    assert_eq!(window_class(&info), Some("browser"));
}

#[test]
#[ignore = "read-only check of a focused XWayland window on the primary monitor"]
fn focused_xwayland_shortcut_target() {
    let id = std::env::var("BDESK_TEST_WINDOW_ID").unwrap();
    let seat = Seat::connect(zbus::blocking::Connection::session().unwrap()).unwrap();
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    assert!(seat.surface(&desktop, &id, true).is_ok());
    seat.active(&desktop, &id).unwrap();
    assert!(seat.active(&desktop, "invalid-window").is_err());
}

#[test]
fn native_frame_does_not_gain_keyboard_focus_from_visibility() {
    assert!(require_document(false).is_err());
    assert!(require_document(true).is_ok());
}
fn require_document(found: bool) -> Check<()> {
    found.then_some(()).ok_or("active_window_required")
}

#[cfg(test)]
mod identity_test;
