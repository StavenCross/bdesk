//! A dialog is actionable only while its managed parent, focused child
//! and accessibility frame all belong to the requested application.
use super::*;
use crate::workspace::{Workspace, manager::normal_client};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::workspace::agent) struct Surface {
    keyboard: Window,
    active: u32,
    parent: u32,
}

impl Surface {
    // Window status is only a hint. Dispatch always checks the live surface.
    pub(super) fn status(ws: &Workspace, pid: u32) -> (&'static str, bool) {
        if let Some(window) = Self::current(ws, pid) {
            return (if window.dialog() { "dialog" } else { "focused" }, true);
        }
        if Window::focused(&ws.x, pid).is_ok() {
            return ("unverified", true);
        }
        let Some(list) = ws.root_windows(b"_NET_CLIENT_LIST", 128) else {
            return ("unverified", false);
        };
        if list
            .value32()
            .is_some_and(|mut ids| ids.any(|id| Window::owned(&ws.x, id, pid).is_some()))
        {
            ("background", false)
        } else if list.bytes_after == 0 && list.value32().is_some() {
            ("no_window", false)
        } else {
            ("unverified", false)
        }
    }

    pub(super) fn current(ws: &Workspace, pid: u32) -> Option<Self> {
        let x = &ws.x;
        let keyboard = Window::focused(x, pid).ok()?;
        let active = ws
            .root_windows(b"_NET_ACTIVE_WINDOW", 1)?
            .value32()?
            .next()?;
        Window::owned(x, active, pid)?;
        if keyboard.id() != active
            && x.query_tree(keyboard.id()).ok()?.reply().ok()?.parent != active
        {
            return None;
        }
        let parent = if normal_client(x, active).is_some() {
            active
        } else {
            let transient = x
                .get_property(
                    false,
                    active,
                    AtomEnum::WM_TRANSIENT_FOR,
                    AtomEnum::WINDOW,
                    0,
                    1,
                )
                .ok()?
                .reply()
                .ok()?;
            let parent = transient.value32()?.next()?;
            if transient.bytes_after != 0 || parent == active {
                return None;
            }
            Window::owned(x, parent, pid)?;
            normal_client(x, parent)?;
            parent
        };
        Some(Self {
            keyboard,
            active,
            parent,
        })
    }

    pub(super) fn dialog(self) -> bool {
        self.active != self.parent
    }

    pub(super) fn editor(self, state: &DesktopState, who: &Session, pid: u32) -> Result<()> {
        if !self.dialog() {
            return (state.draft(who)?.0.pid == pid).then_some(()).ok_or(STALE);
        }
        let draft = state.latest(who)?;
        if draft.pid != pid || draft.private_window() != Some(self.parent) {
            return Err(STALE);
        }
        draft.document(&state.bus)
    }
}
