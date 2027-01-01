//! Bind a query to the selected native surface.
use super::*;
pub(in crate::workspace::agent) enum Selected {
    Private(Surface, bool, u32),
    Personal {
        candidate: Option<(u32, String)>,
        id: String,
        dialog: bool,
        web: bool,
    },
}

impl Selected {
    pub(super) fn mark(&self, state: &DesktopState, owner: &Seat, peer: u32, target: &Control) {
        if let Backend::Private(ws) = &state.backend {
            let bounds = state.desktop.control_bounds(peer, target).ok();
            owner.private_focus(ws, self.client_pid(peer), bounds);
        }
    }
    pub(super) fn client_pid(&self, peer: u32) -> u32 {
        if let Self::Private(_, _, pid) = self {
            *pid
        } else {
            peer
        }
    }
    pub(super) fn scan(
        &self,
        desktop: &bdesk::accessibility::Desktop,
        pid: u32,
        start: i32,
        path: Option<&[i32]>,
    ) -> std::result::Result<bdesk::accessibility::ControlPage, &'static str> {
        let web = matches!(
            self,
            Self::Private(_, true, _) | Self::Personal { web: true, .. }
        );
        desktop.explore(pid, self.dialog(), web, start, path)
    }
    pub(super) fn dialog(&self) -> bool {
        match self {
            Self::Private(s, _, _) => s.dialog(),
            Self::Personal { dialog, .. } => *dialog,
        }
    }
    pub(super) fn check(
        &self,
        state: &DesktopState,
        who: &Session,
        peer: u32,
        editor: bool,
    ) -> Result<()> {
        match (self, &state.backend) {
            (Self::Private(s, web, client), Backend::Private(ws)) => {
                let pid = *client;
                if *web && super::super::focus::single_client(ws, pid).is_none() {
                    return Err(STALE);
                }
                if editor {
                    s.editor(state, who, pid)?;
                } else if state.app_peer(who, pid) != Ok(peer) {
                    return Err(STALE);
                }
                (Surface::current(ws, pid) == Some(*s))
                    .then_some(())
                    .ok_or(STALE)
            }
            (
                Self::Personal {
                    id, dialog, web, ..
                },
                Backend::Personal { seat, .. },
            ) => (seat.surface(&state.desktop, id, *web) == Ok((peer, *dialog)))
                .then_some(())
                .ok_or(STALE),
            _ => Err(STALE),
        }
    }
}
