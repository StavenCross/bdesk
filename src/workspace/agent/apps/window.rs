//! Window-relative fallback for applications without an accessibility tree.
use super::*;
use crate::workspace::Workspace;

pub(in crate::workspace::agent) fn active(ws: &Workspace, pid: u32) -> Result<Window> {
    let unavailable = ("refused", "application_not_focused");
    let id = ws
        .root_windows(b"_NET_ACTIVE_WINDOW", 1)
        .and_then(|r| r.value32()?.next())
        .ok_or(unavailable)?;
    Window::client(&ws.x, pid, id).map_err(|_| unavailable)
}

impl DesktopState {
    pub(super) fn observe_window(&mut self, who: &Session, app: &str) -> Result<Value> {
        let Backend::Private(ws) = &self.backend else {
            return Err(STALE);
        };
        let client = active(ws, self.app_pid(who, app)?)?;
        let (_, _, width, height) = client.bounds();
        let reference = nonce().map_err(|e| ("unavailable", e))?;
        self.scan = Some(Scan::Window {
            reference: reference.clone(),
            app: app.into(),
            client,
        });
        Ok(json!({"ref":reference,"width":width,"height":height}))
    }

    pub(in crate::workspace::agent) fn window_action(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        op: &str,
        arg: &str,
        body: &str,
    ) -> Result<Value> {
        let Some(Scan::Window {
            reference,
            app,
            client,
        }) = self.scan.take()
        else {
            return Err(STALE);
        };
        if reference != arg {
            return Err(STALE);
        }
        let Backend::Private(ws) = &self.backend else {
            return Err(STALE);
        };
        let pid = self.app_pid(who, &app)?;
        let check = || {
            if active(ws, pid)? != client {
                return Err(STALE);
            }
            seat.get()?
                .control
                .validate(who, proof, Instant::now())
                .map_err(|e| ("refused", e))
        };
        let bounds = client.bounds();
        if op == "crop" {
            check()?;
            let _flight = seat.begin(who, proof, "crop")?;
            let result = region::crop(ws, client, bounds, body)?;
            check()?;
            return Ok(result);
        }
        let action = if op == "point" { "hover" } else { op };
        ws.point(
            pid,
            bounds,
            body,
            action,
            || {
                check()?;
                seat.begin(who, proof, "point")
            },
            seat,
        )
    }
}
