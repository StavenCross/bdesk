//! Activate a selected primary KWin window or one unambiguous private child.
use super::*;
use bdesk::directed::Window;
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, MapState},
};

const UNVERIFIED: (&str, &str) = ("refused", "private_focus_unavailable");
const LOST: (&str, &str) = ("unknown", "private_focus_unverified");

impl DesktopState {
    pub(super) fn focus(
        &mut self,
        client: &Session,
        seat: &crate::workspace::seat::Seat,
        proof: &str,
        reference: &str,
    ) -> Result<Value> {
        self.invalidate();
        let ws = match &self.backend {
            Backend::Private(ws) => ws,
            Backend::Personal { seat: host, .. } => {
                let _flight = seat.begin(client, proof, "focus")?;
                host.focus(reference, || {
                    seat.get().map_err(|e| e.1)?.control.validate(
                        client,
                        proof,
                        std::time::Instant::now(),
                    )
                })
                .map_err(|e| {
                    if e == "focus_unverified" {
                        ("unknown", e)
                    } else {
                        ("refused", e)
                    }
                })?;
                return Ok(json!({"status":"dispatched","next":"controls"}));
            }
        };
        let x = &ws.x;
        let draft = (reference == "editor")
            .then(|| self.latest(client))
            .transpose()?;
        let owned = || self.apps.iter().filter(|a| &a.owner == client);
        let pid = match draft {
            Some(d) if d.pid != 0 => d.pid,
            Some(_) => return Err(UNVERIFIED),
            None => owned().find(|a| a.id == reference).ok_or(UNVERIFIED)?.pid,
        };
        let current = || ws.root_windows(b"_NET_ACTIVE_WINDOW", 1)?.value32()?.next();
        let active = current().ok_or(UNVERIFIED)?;
        let source = self
            .drafts
            .iter()
            .find(|d| d.pid != 0 && d.private_window() == Some(active))
            .map(|d| d.pid)
            .or_else(|| {
                owned()
                    .find(|a| Window::owned(x, active, a.pid).is_some())
                    .map(|a| a.pid)
            })
            // Private Chrome is tracked separately from registered apps.
            // It can only be the source of a deliberate focus request.
            .or_else(|| {
                ws.chrome.filter(|pid| {
                    ws.children.0.iter().any(|c| c.id() == *pid)
                        && Window::owned(x, active, *pid).is_some()
                })
            })
            .ok_or(UNVERIFIED)?;
        // A modal or a second top-level for either process makes focus ambiguous.
        let single = |pid| single_client(ws, pid).ok_or(UNVERIFIED);
        let target = single(pid)?;
        if single(source)? != active || draft.is_some_and(|d| d.private_window() != Some(target)) {
            return Err(UNVERIFIED);
        }
        for id in [target, active] {
            crate::workspace::manager::normal_client(x, id).ok_or(UNVERIFIED)?;
        }
        if x.get_window_attributes(target)
            .map_err(|_| UNVERIFIED)?
            .reply()
            .map_err(|_| UNVERIFIED)?
            .map_state
            != MapState::VIEWABLE
        {
            return Err(UNVERIFIED);
        }
        // GTK may direct keyboard focus to a child of its managed window.
        let focused = |id, pid| {
            current() == Some(id)
                && Window::workspace_focus(x, pid).is_ok_and(|w| {
                    w.id() == id
                        || x.query_tree(w.id())
                            .ok()
                            .and_then(|query| query.reply().ok())
                            .is_some_and(|r| r.parent == id)
                })
        };
        let verified = || focused(target, pid) && draft.is_none_or(|d| d.window(&self.bus).is_ok());
        let result = json!({"focused":true,"observation_required":true});
        if let Some(d) = draft {
            d.document(&self.bus)?;
        }
        if active == target {
            return verified().then_some(result).ok_or(UNVERIFIED);
        }
        let atom = x
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .map_err(|_| UNVERIFIED)?
            .reply()
            .map_err(|_| UNVERIFIED)?
            .atom;
        if atom == 0 || !focused(active, source) {
            return Err(UNVERIFIED);
        }
        // Ask our own Openbox to activate the window. Never synthesize a click.
        let event = ClientMessageEvent::new(32, target, atom, [2, 0, active, 0, 0]);
        let _flight = seat.begin(client, proof, "focus")?;
        x.send_event(
            false,
            x.setup().roots[0].root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )
        .map_err(|_| LOST)?
        .check()
        .map_err(|_| LOST)?;
        wait(|| verified().then_some(()), "private_focus_unverified").map_err(|_| LOST)?;
        seat.get()
            .map_err(|_| LOST)?
            .control
            .validate(client, proof, std::time::Instant::now())
            .map_err(|_| LOST)?;
        Ok(result)
    }
}

// A PID alone cannot choose between two top-level clients.
pub(super) fn single_client(ws: &crate::workspace::Workspace, pid: u32) -> Option<u32> {
    let list = ws
        .root_windows(b"_NET_CLIENT_LIST", 128)
        .filter(|r| r.bytes_after == 0)?;
    let mut windows = list
        .value32()?
        .filter(|w| Window::owned(&ws.x, *w, pid).is_some());
    let id = windows.next()?;
    windows.next().is_none().then_some(id)
}
