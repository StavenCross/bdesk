//! Share control references between private children and existing personal windows.
//! Each control targets one observed frame under the current checkout.
mod catalog;
mod discovery;
pub(super) mod shortcut;
mod surface;
#[cfg(test)]
mod visual;
pub(super) mod window;
use super::*;
use crate::workspace::seat::Seat;
use bdesk::{accessibility::Control, directed::Window};
use catalog::Launch;
use std::time::Instant;
use surface::Surface;
const GONE: (&str, &str) = ("unavailable", "application_unavailable");
const STALE: (&str, &str) = ("refused", "stale_control");

pub(super) struct App {
    pub(super) owner: Session,
    pub(super) id: String,
    name: String,
    pub(super) pid: u32,
}
pub(super) enum Scan {
    Window {
        reference: String,
        app: String,
        client: Window,
    },
    Controls {
        pid: u32,
        window: discovery::Selected,
        editor: bool,
        items: Vec<(String, Control)>,
    },
}

impl DesktopState {
    pub(super) fn app_pid(&self, who: &Session, id: &str) -> Result<u32> {
        if id == "editor" {
            return Ok(self.latest(who)?.pid);
        }
        self.apps
            .iter()
            .find(|a| &a.owner == who && a.id == id)
            .map(|a| a.pid)
            .ok_or(GONE)
    }
    pub(super) fn app(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        op: &str,
        arg: &str,
        text: &str,
    ) -> Result<Value> {
        let private = || match &self.backend {
            Backend::Private(ws) => Ok(ws),
            _ => Err(("refused", "private_only")),
        };
        let validate = || {
            seat.get()?
                .control
                .validate(who, proof, Instant::now())
                .map_err(|e| ("refused", e))
        };
        validate()?;
        if op == "find" {
            let Backend::Personal { seat, .. } = &self.backend else {
                return Err(("refused", "personal_only"));
            };
            let result = seat.find(arg).map_err(|e| ("refused", e))?;
            validate()?;
            return Ok(result);
        }
        let previous = self.scan.take();
        self.observation = None;
        match op {
            "window" => self.observe_window(who, arg),
            "shortcut" => self.shortcut(who, seat, proof, arg, text),
            "focus" if !matches!(&previous, Some(Scan::Controls { items, .. }) if items.iter().any(|(r, _)| r == arg)) => {
                self.focus(who, seat, proof, arg)
            }
            "launch" => {
                if let Backend::Personal { seat: display, .. } = &self.backend {
                    use super::super::backend::personal_command;
                    let (mut cmd, receipt) = match catalog::resolve(arg, true)? {
                        Launch::Direct(program) => (
                            personal_command(&program, false)?,
                            json!({"state":"started","next":"find"}),
                        ),
                        Launch::Desktop(path) => {
                            let mut cmd = personal_command("/usr/bin/gio", false)?;
                            cmd.arg("launch").arg(path);
                            (
                                cmd,
                                json!({"state":"dispatched","observation_required":true,"next":"find"}),
                            )
                        }
                    };
                    display.monitor().map_err(|e| ("refused", e))?;
                    let _flight = seat.begin(who, proof, "launch")?;
                    let child = cmd
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .map_err(|_| ("unavailable", "application_launch"))?;
                    self.backend.editors().push(child);
                    return Ok(receipt);
                }
                let Launch::Direct(program) = catalog::resolve(arg, false)? else {
                    return Err(GONE);
                };
                let mut cmd = private()?.command(&program);
                let id = nonce().map_err(|e| ("unavailable", e))?;
                let _flight = seat.begin(who, proof, "launch")?;
                let child = cmd
                    .spawn()
                    .map_err(|_| ("unavailable", "application_launch"))?;
                let pid = child.id();
                self.backend.editors().push(child);
                self.apps.push(App {
                    owner: who.clone(),
                    id: id.clone(),
                    name: arg.to_owned(),
                    pid,
                });
                Ok(json!({"app":id,"state":"started","next":"controls"}))
            }
            "list" if arg == "available" => {
                let ids = catalog::available(matches!(&self.backend, Backend::Personal { .. }))?;
                validate()?;
                Ok(json!({"ids":ids}))
            }
            "list" if arg == "owned" => {
                let ws = private()?;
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
            "controls" | "focused" | "wait" => self.discover(who, op, arg, validate),
            "inspect" | "focus" | "hover" | "click" | "double-click" | "right-click"
            | "scroll-up" | "scroll-down" | "press" | "type" | "read" | "select" | "insert"
            | "append" => {
                let Scan::Controls {
                    pid,
                    window,
                    editor,
                    items,
                } = previous.ok_or(STALE)?
                else {
                    return Err(STALE);
                };
                let target = items.into_iter().find(|(r, _)| r == arg).ok_or(STALE)?.1;
                let check = || {
                    window.check(self, who, pid, editor)?;
                    validate()
                };
                check()?;
                if op == "inspect" {
                    let (controls, actions) = self
                        .desktop
                        .inspect(pid, window.dialog(), &target)
                        .map_err(|e| ("refused", e))?;
                    check()?;
                    let bounds = self.desktop.control_bounds(pid, &target).ok();
                    let mut reply = self.publish_controls(pid, window, editor, controls)?;
                    if let Some(rect) = bounds {
                        reply["bounds"] = json!(rect)
                    }
                    reply["actions"] = json!(actions);
                    return Ok(reply);
                }
                if op == "focus" {
                    let _flight = seat.begin(who, proof, "focus")?;
                    self.desktop
                        .focus_control(pid, &target, || check().map_err(|e| e.1))
                        .map_err(|e| match e {
                            "unknown" => ("unknown", "focus_unverified"),
                            other => ("refused", other),
                        })?;
                    return Ok(json!({"status":"dispatched"}));
                }
                if op == "read" {
                    let data = self
                        .desktop
                        .read_entry(pid, &target, text)
                        .map_err(|e| ("refused", e))?;
                    check()?;
                    return Ok(data);
                }
                if matches!(op, "type" | "select" | "insert" | "append") {
                    let action = match op {
                        "type" => "type",
                        "select" => "select",
                        "insert" => "insert",
                        _ => "append",
                    };
                    let _flight = seat.begin(who, proof, action)?;
                    self.desktop
                        .edit_entry(pid, &target, action, text, || check().map_err(|e| e.1))
                        .map_err(|e| match e {
                            "unknown" => ("unknown", "entry_unverified"),
                            other => ("refused", other),
                        })?;
                    return Ok(if op == "type" {
                        json!({"filled":true,"status":"dispatched"})
                    } else {
                        json!({"status":"dispatched"})
                    });
                }
                if op != "press" {
                    let bounds = self
                        .desktop
                        .control_bounds(pid, &target)
                        .map_err(|e| ("refused", e))?;
                    let confirm = || {
                        if self.desktop.control_bounds(pid, &target).ok() != Some(bounds) {
                            return Err(STALE);
                        }
                        check()
                    };
                    return private()?.point(
                        pid,
                        bounds,
                        &format!("{},{}", bounds.2 / 2, bounds.3 / 2),
                        op,
                        || {
                            confirm()?;
                            seat.begin(who, proof, "point")
                        },
                        seat,
                    );
                }
                let _flight = seat.begin(who, proof, "press")?;
                self.desktop
                    .press(pid, &target, || check().map_err(|e| e.1))
                    .map_err(|e| match e {
                        "unknown" | "declined" => ("unknown", "press_unverified"),
                        other => ("refused", other),
                    })?;
                if matches!(target.role, "checkbox" | "toggle") {
                    let checked = wait(
                        || {
                            check().ok()?;
                            self.desktop
                                .controls_on(pid, window.dialog())
                                .ok()?
                                .into_iter()
                                .find(|c| c.same_control(&target) && c.checked != target.checked)
                                .map(|c| c.checked)
                        },
                        "press_unverified",
                    )
                    .map_err(|e| ("unknown", e.1))?;
                    Ok(json!({"checked":checked}))
                } else {
                    Ok(json!({"acknowledged":true,"observation_required":true}))
                }
            }
            _ => Err(("refused", "invalid_command")),
        }
    }
}
