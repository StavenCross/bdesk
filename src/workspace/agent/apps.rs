//! Share control references between private children and existing personal windows.
//! Each control targets one observed frame under the current checkout.
mod catalog;
mod context;
pub(super) use context::{Context, authorized};
mod discovery;
#[cfg(test)]
mod electron;
mod launch;
mod maps;
mod publish;
mod selected;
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
    pub(super) session: Option<u32>,
}
pub(super) use publish::{Binding, Scan};
impl DesktopState {
    pub(super) fn app(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        (op, arg, text): (&str, &str, &str),
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        let private = || match &self.backend {
            Backend::Private(ws) => Ok(ws),
            _ => Err(("refused", "private_only")),
        };
        let validate = || authorized(seat, who, proof, &live);
        validate()?;
        if op == "find" {
            let Backend::Personal { seat, .. } = &self.backend else {
                return Err(("refused", "personal_only"));
            };
            let result = seat.find(arg).map_err(|e| ("refused", e))?;
            validate()?;
            return Ok(result);
        }
        let web = matches!(op, "web" | "web-tree" | "diagnose-web");
        let previous = self.scan.take();
        self.observation = None;
        match op {
            "window" => self.observe_window(who, arg),
            "shortcut" => self.shortcut(who, seat, proof, arg, text),
            "focus" if !matches!(&previous, Some(Scan::Controls { items, .. }) if items.iter().any(|(r, _)| r == arg)) => {
                self.focus(who, seat, proof, arg)
            }
            "launch" | "launch-electron" => {
                self.launch_app(who, seat, proof, arg, op == "launch-electron")
            }
            "search" => {
                let result =
                    catalog::search(arg, matches!(&self.backend, Backend::Personal { .. }))?;
                validate()?;
                Ok(result)
            }
            "list" if arg == "available" => {
                let ids = catalog::available(matches!(&self.backend, Backend::Personal { .. }))?;
                validate()?;
                Ok(json!({"ids":ids}))
            }
            "list" if arg == "owned" => self.owned_apps(who, private()?, validate),
            "controls" | "focused" | "wait" | "web" | "tree" | "web-tree" | "diagnose"
            | "diagnose-web" => self.discover(who, op, arg, (web, None), seat, validate),
            "options" | "inspect" | "invoke" | "focus" | "hover" | "click" | "double-click"
            | "right-click" | "scroll-up" | "scroll-down" | "press" | "type" | "read"
            | "select" | "insert" | "append" | "choose" | "expand" | "collapse" | "set-value" => {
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
                let mark = || window.mark(self, seat, pid, &target);
                if op == "invoke" {
                    let _flight = seat.begin(who, proof, "control")?;
                    self.desktop
                        .invoke_action(pid, window.dialog(), &target, text, || {
                            check().map_err(|e| e.1)?;
                            live().then_some(()).ok_or("caller_gone")
                        })
                        .map_err(|e| match e {
                            "unknown" | "declined" => ("unknown", "control_unverified"),
                            other => ("refused", other),
                        })?;
                    return Ok(json!({"status":"dispatched"}));
                }
                if op == "options" {
                    let controls = self
                        .desktop
                        .options(pid, &target)
                        .map_err(|e| ("refused", e))?;
                    check()?;
                    return self.publish_controls(pid, window, editor, controls, None);
                }
                if op == "inspect" {
                    let (mut controls, mut actions) = self
                        .desktop
                        .inspect(pid, window.dialog(), &target)
                        .map_err(|e| ("refused", e))?;
                    let offset = if text.is_empty() {
                        0
                    } else {
                        text.parse().map_err(|_| ("refused", "invalid_offset"))?
                    };
                    let details = self
                        .desktop
                        .describe(&mut controls[0], &mut actions, offset, pid, window.dialog())
                        .map_err(|e| ("refused", e))?;
                    let bounds = self.desktop.control_bounds(pid, &controls[0]).ok();
                    let map = |id: &str, web, rect| match &self.backend {
                        Backend::Personal { seat, .. } => seat.control_point(id, web, rect),
                        _ => None,
                    };
                    actions.extend_from_slice(window.pointer_actions(bounds, map));
                    check()?;
                    crate::map::observe(
                        || window.map_id(self, who),
                        window.dialog(),
                        &controls,
                        Some(&details),
                        vec![],
                    );
                    let mut reply =
                        self.publish_controls(pid, window, editor, controls, Some(&details))?;
                    if let Some(rect) = bounds {
                        reply["bounds"] = json!(rect)
                    }
                    reply["actions"] = json!(actions);
                    reply["native"] = details;
                    return Ok(reply);
                }
                if matches!(op, "choose" | "expand" | "collapse" | "set-value") {
                    let _flight = seat.begin(who, proof, "control")?;
                    let data = self
                        .desktop
                        .change_control(
                            pid,
                            &target,
                            op,
                            text,
                            || check().map_err(|e| e.1),
                            || validate().map_err(|e| e.1),
                        )
                        .map_err(|e| match e {
                            "unknown" | "declined" => ("unknown", "control_unverified"),
                            _ => ("refused", e),
                        })?;
                    check().map_err(|_| ("unknown", "control_unverified"))?;
                    return Ok(data);
                }
                if op == "focus" {
                    let _flight = seat.begin(who, proof, "focus")?;
                    self.desktop
                        .focus_control(pid, &target, || check().map_err(|e| e.1))
                        .map_err(|e| match e {
                            "unknown" => ("unknown", "focus_unverified"),
                            other => ("refused", other),
                        })?;
                    mark();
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
                    mark();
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
                    if let (
                        Backend::Personal { seat: display, .. },
                        discovery::Selected::Personal { id, web, .. },
                    ) = (&self.backend, &window)
                    {
                        let point = || display.control_point(id, *web, bounds);
                        let [x, y] = point().ok_or(("refused", "no_control_geometry"))?;
                        return self.checked_input(
                            who,
                            seat,
                            proof,
                            "desktop",
                            ("pointer", &format!("{op}:{x},{y}")),
                            (&live, || {
                                confirm()?;
                                (point() == Some([x, y])).then_some(()).ok_or(STALE)
                            }),
                        );
                    }
                    return private()?.point(
                        window.client_pid(pid),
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
                            window
                                .scan(
                                    &self.desktop,
                                    pid,
                                    target.child_start,
                                    target
                                        .branch
                                        .as_deref()
                                        .and_then(|p| p.split_last().map(|(_, rest)| rest)),
                                )
                                .ok()?
                                .controls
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
