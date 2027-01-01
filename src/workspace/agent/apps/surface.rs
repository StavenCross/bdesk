//! Keep the focused client and its transient parent bound to one owned process.
use super::*;
use crate::workspace::{Workspace, manager::normal_client};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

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
        if Window::workspace_focus(&ws.x, pid).is_ok() {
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
        let keyboard = Window::workspace_focus(x, pid).ok()?;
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
            if normal_client(x, parent).is_none() {
                // A standalone dialog may be transient for an unmapped group
                // leader. Require an explicit managed dialog, not a popup.
                let atom = |name: &[u8]| {
                    x.intern_atom(true, name)
                        .ok()?
                        .reply()
                        .ok()
                        .map(|a| a.atom)
                        .filter(|a| *a != 0)
                };
                let kind = x
                    .get_property(
                        false,
                        active,
                        atom(b"_NET_WM_WINDOW_TYPE")?,
                        AtomEnum::ATOM,
                        0,
                        1,
                    )
                    .ok()?
                    .reply()
                    .ok()?;
                let clients = ws.root_windows(b"_NET_CLIENT_LIST", 128)?;
                if kind.value32()?.next()? != atom(b"_NET_WM_WINDOW_TYPE_DIALOG")?
                    || x.get_window_attributes(parent)
                        .ok()?
                        .reply()
                        .ok()?
                        .map_state
                        != MapState::UNMAPPED
                    || !clients.value32()?.any(|id| id == active)
                {
                    return None;
                }
            }
            parent
        };
        Some(Self {
            keyboard,
            active,
            parent,
        })
    }

    // Keyboard focus may move between child widgets during a read.
    pub(super) fn identity(self) -> (u32, u32) {
        (self.active, self.parent)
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

impl DesktopState {
    pub(super) fn owned_apps(
        &self,
        who: &Session,
        ws: &Workspace,
        validate: impl Fn() -> Result<()>,
    ) -> Result<Value> {
        let apps = self
            .apps
            .iter()
            .filter(|a| &a.owner == who)
            .map(|a| {
                let (state, focused) = Surface::status(ws, a.pid);
                json!({"app":a.id,"name":a.name,"focused":focused,"state":state})
            })
            .collect::<Vec<_>>();
        validate()?;
        Ok(json!({"apps":apps}))
    }
}
