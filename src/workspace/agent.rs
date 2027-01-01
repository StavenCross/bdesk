//! First native workflow. Keep unsaved documents alive on release and only
//! allow the creating session to operate its draft after a new observation.
mod apps;
#[cfg(test)]
mod close_test;
mod focus;
mod launch;
mod observe;
mod plan;
pub(crate) use plan::valid_guide_plan;
mod region;
mod vision;
use super::{
    FAILED, Result,
    backend::{Backend, Target},
    wait,
};
use bdesk::{
    accessibility::{Desktop, Editor, TextToolkit},
    checkout::{Session, nonce},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

use super::draft::Draft;
mod foreground;
use zbus::blocking::Connection;
struct Observation {
    foreground: Option<foreground::Target>,
    reference: String,
    previous: String,
    node: (String, String),
    bounds: Option<(i32, i32, i32, i32)>,
}
pub(super) struct DesktopState {
    pub(super) backend: Backend,
    desktop: Desktop,
    pub(super) handoff_pending: bool,
    pub(super) browser: crate::browser::task::Private,
    drafts: Vec<Draft>,
    apps: Vec<apps::App>,
    scan: Option<apps::Scan>,
    observation: Option<Observation>,
    image: Option<vision::View>,
    pub(super) bus: Connection,
}
impl DesktopState {
    pub(super) fn workspace_sender(&self, pid: u32, owner: Option<&Session>) -> bool {
        use bdesk::accessibility::in_session;
        rustix::process::getsid(None)
            .is_ok_and(|sid| in_session(pid, sid.as_raw_nonzero().get() as u32))
            || self.apps.iter().any(|app| {
                owner.is_none_or(|o| o == &app.owner)
                    && app
                        .session
                        .is_some_and(|sid| in_session(pid, sid) && in_session(app.pid, sid))
            })
    }
    pub fn start(target: Target) -> Result<Self> {
        let (backend, bus, desktop) = Backend::start(target)?;
        Ok(Self {
            backend,
            bus,
            desktop,
            browser: Default::default(),
            handoff_pending: false,
            drafts: Vec::new(),
            apps: vec![],
            scan: None,
            observation: None,
            image: None,
        })
    }

    pub fn invalidate(&mut self) {
        self.image = None;
        self.scan = None;
        self.observation = None
    }
    #[cfg(test)]
    pub fn dispatch(
        &mut self,
        client: &Session,
        seat: &super::seat::Seat,
        proof: &str,
        op: &str,
        arg: &str,
        body: &str,
    ) -> Result<Value> {
        self.dispatch_live(client, seat, proof, (op, arg, body), || true)
    }
    pub(super) fn dispatch_live(
        &mut self,
        client: &Session,
        seat: &super::seat::Seat,
        proof: &str,
        (op, arg, body): (&str, &str, &str),
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        if op == "screen-check" {
            return self.backend.screen_check(client, seat, proof);
        }
        self.backend.check()?;
        self.collect_editors();
        if op == "plan" {
            return self.plan(client, seat, proof, arg, body, &live);
        }
        if matches!(op, "keys" | "paste") && matches!(self.backend, Backend::Private(_)) {
            return self.bound_shortcut(client, seat, proof, (arg, op, body), None, &live);
        }
        if matches!(op, "keys" | "paste" | "pointer") {
            return self.foreground_input(client, seat, proof, arg, (op, body), live);
        }
        if op == "screenshot" {
            return self.screenshot(client, seat, proof, arg, body == "file");
        }
        if op == "app" {
            // App verbs carry a target only. An absent edit payload must never mean clear.
            if matches!(arg, "type" | "append" | "insert" | "select" | "shortcut") {
                return Err(("refused", "invalid_command"));
            }
            return self.app_reply(client, seat, proof, (arg, body, ""), live);
        }
        if matches!(
            op,
            "insert" | "select" | "shortcut" | "read" | "set-value" | "invoke" | "inspect"
        ) || (matches!(op, "type" | "append") && self.scan.is_some())
        {
            return self.app_reply(client, seat, proof, (op, arg, body), live);
        }
        if matches!(op, "crop" | "point" | "click" | "drag")
            && matches!(self.scan, Some(apps::Scan::Window { .. }))
        {
            return self.window_action(client, seat, proof, op, arg, body);
        }
        self.scan = None;
        if op == "browser" {
            let Backend::Private(ws) = &mut self.backend else {
                return Err(("refused", "private_only"));
            };
            self.observation = None;
            return ws.browse(&mut self.browser, client, seat, proof, arg, body);
        }
        match op {
            "chrome" if arg.is_empty() && body.is_empty() => {
                self.invalidate();
                let Backend::Private(ws) = &mut self.backend else {
                    return Err(("refused", "private_only"));
                };
                ws.private_chrome(&mut self.browser, || seat.begin(client, proof, "chrome"))
            }
            "observe" => self.observe(client),
            "new" | "new-x11" | "reopen" => self.launch(client, seat, proof, op, arg),
            "key" | "click" | "drag" | "hover" => self.direct(client, seat, proof, op, arg, body),
            "focus" => self.focus(client, seat, proof, "editor"),
            "type" | "append" | "save" | "close" | "point" | "crop" => {
                let Some(Observation {
                    reference,
                    previous,
                    node,
                    bounds,
                    ..
                }) = self.observation.take()
                else {
                    return Err(("refused", "observe_again"));
                };
                if arg != reference {
                    return Err(("refused", "stale_observation"));
                }
                let (draft, editor) = self.draft(client)?;
                if editor.identity() != node
                    || editor.text().map_err(|e| ("refused", e))? != previous
                {
                    return Err(("refused", "document_changed"));
                }
                let index = self.index(client)?;
                if matches!(op, "point" | "crop") {
                    let Backend::Private(ws) = &self.backend else {
                        return Err(("refused", "private_only"));
                    };
                    let bounds = bounds.ok_or(("refused", "no_geometry"))?;
                    let check = || {
                        draft.window(&self.bus)?;
                        if editor.bounds() != Ok(bounds) {
                            return Err(("refused", "geometry_changed"));
                        }
                        Ok(())
                    };
                    if op == "point" {
                        return ws.point(
                            draft.pid,
                            bounds,
                            body,
                            "hover",
                            || {
                                check()?;
                                seat.begin(client, proof, "point")
                            },
                            seat,
                        );
                    }
                    check()?;
                    let _flight = seat.begin(client, proof, "crop")?;
                    let result = region::crop(
                        ws,
                        bdesk::directed::Window::focused(&ws.x, draft.pid)
                            .map_err(|e| ("refused", e))?,
                        bounds,
                        body,
                    )?;
                    check()?;
                    if editor.text().as_deref() != Ok(previous.as_str()) {
                        return Err(("refused", "document_changed"));
                    }
                    seat.get()?
                        .control
                        .validate(client, proof, std::time::Instant::now())
                        .map_err(|e| ("refused", e))?;
                    return Ok(result);
                }
                if op == "close" {
                    self.backend.confirm(draft)?;
                    let _flight = draft.close(&self.bus, || seat.begin(client, proof, "close"))?;
                    let pid = draft.pid;
                    self.backend.wait_closed(pid)?;
                    self.drafts[index].peer = None;
                    self.drafts[index].pid = 0;
                    return Ok(json!({"closed":true}));
                }
                let action = match op {
                    "type" => "type",
                    "append" => "append",
                    _ => "save",
                };
                // Read-only discovery may stall. Check authority at the point
                // where the accessibility service is about to receive an effect.
                let mut flight = None;
                let before = || {
                    self.backend.confirm(draft).map_err(|e| e.1)?;
                    draft.window(&self.bus).map_err(|e| e.1)?;
                    if editor.text()? != previous {
                        return Err("document_changed");
                    }
                    flight = Some(seat.begin(client, proof, action).map_err(|e| e.1)?);
                    Ok(())
                };
                if op != "save" {
                    if op == "append" {
                        Draft::check_insertion(&previous, body)?;
                    } else if body.contains('\0') || body.len() > 65536 {
                        return Err(("refused", "invalid_text"));
                    }
                    let result = if op == "type" {
                        editor.replace_checked(body, before)
                    } else {
                        editor.append_checked(TextToolkit::Qt, &previous, body, before)
                    };
                    result.map_err(|e| {
                        (
                            if flight.is_some() {
                                "unknown"
                            } else {
                                "refused"
                            },
                            e,
                        )
                    })?;
                    if let Backend::Private(ws) = &self.backend {
                        seat.private_focus(ws, draft.pid, editor.bounds().ok());
                    }
                    self.observe(client)
                        .map_err(|_| ("unknown", "observe_after_edit"))
                } else {
                    editor.activate_checked("Save", before).map_err(|e| {
                        (
                            if flight.is_some() {
                                "unknown"
                            } else {
                                "refused"
                            },
                            e,
                        )
                    })?;
                    Ok(json!({"status":"dispatched","action":"save"}))
                }
            }
            _ => Err(FAILED),
        }
    }
}

// This is per process. An already-running single-instance app must be
// reopened by its owner for the new environment to take effect.
pub(super) fn electron(cmd: &mut std::process::Command) {
    cmd.env("ACCESSIBILITY_ENABLED", "1")
        .arg("--force-renderer-accessibility");
}
