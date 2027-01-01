//! Share control references across ordinary queries, waits and targeted inspection.
use super::*;

pub(super) use super::selected::Selected;
#[derive(serde::Deserialize)]
struct Query(
    String,
    String,
    Option<String>,
    #[serde(default)] Option<String>,
    #[serde(default)] Option<String>,
    #[serde(default)] bool,
    #[serde(default)] Option<String>,
);

fn matches_search(name: &str, term: Option<&str>) -> bool {
    term.is_none_or(|s| name.to_lowercase().contains(s))
}
impl Query {
    fn offset(&self) -> Option<(i32, usize)> {
        page_offset(self.3.as_deref().unwrap_or("0"))
    }
}

impl DesktopState {
    pub(in crate::workspace::agent) fn discover(
        &mut self,
        who: &Session,
        op: &str,
        arg: &str,
        web: bool,
        owner: &Seat,
        validate: impl Fn() -> Result<()>,
    ) -> Result<Value> {
        let filter: Option<Query> = if arg.starts_with('[') {
            Some(serde_json::from_str(arg).map_err(|_| ("refused", "invalid_query"))?)
        } else {
            None
        };
        let arg = filter.as_ref().map_or(arg, |q| q.0.as_str());
        let (start, offset) = filter
            .as_ref()
            .map_or(Some((0, 0)), Query::offset)
            .ok_or(("refused", "invalid_offset"))?;
        // A result heading may be visible without supporting input. Only wait
        // requires enabled controls. Plan checks ask whether a match is present.
        let waiting = matches!(op, "wait" | "present");
        let tree = matches!(op, "tree" | "web-tree");
        let diagnostic = matches!(op, "diagnose" | "diagnose-web");
        let path = filter
            .as_ref()
            .and_then(|q| q.4.as_deref())
            .map(parse_path)
            .transpose()?;
        if !tree && path.is_some() {
            return Err(("refused", "invalid_path"));
        }
        let branch = tree.then_some(path.unwrap_or_default());
        let search = filter
            .as_ref()
            .and_then(|q| q.6.as_ref())
            .map(|s| s.to_lowercase());
        let editor = matches!(self.backend, Backend::Private(_)) && arg == "editor";
        let mut reason = None;
        let mut client = None;
        let mut provider = None;
        let mut wake = web.then_some(&self.desktop);
        let mut unavailable = || {
            if let Some(desktop) = wake.take() {
                let _ = desktop.request_provider();
            }
            Some("accessibility_unavailable")
        };
        let (pid, window, controls, partial, more_children, counts) = wait(
            || {
                if let Err(e) = validate() {
                    return Some(Err(e));
                }
                let (pid, window) = match &self.backend {
                    Backend::Private(ws) => {
                        let pid = match self.app_pid(who, arg) {
                            Ok(pid) => pid,
                            Err(e) => return Some(Err(e)),
                        };
                        if rustix::process::Pid::from_raw(pid as i32)
                            .is_some_and(|p| crate::workspace::seat::child_exited(p) == Ok(true))
                        {
                            return Some(Err(GONE));
                        }
                        if web && super::super::focus::single_client(ws, pid).is_none() {
                            return Some(Err(("refused", "ambiguous_window")));
                        }
                        let surface = Surface::current(ws, pid)?;
                        if *client.get_or_insert(surface.identity()) != surface.identity() {
                            return Some(Err(("refused", "window_changed")));
                        }
                        let peer = if editor {
                            pid
                        } else {
                            match self.app_peer(who, pid) {
                                Ok(peer) => peer,
                                Err("no_app") => {
                                    reason = unavailable();
                                    return None;
                                }
                                Err(e) => return Some(Err(("unavailable", e))),
                            }
                        };
                        (peer, Selected::Private(surface, web, pid))
                    }
                    Backend::Personal { seat, .. } => {
                        let ((pid, dialog), candidate) =
                            match seat.surface_info(&self.desktop, arg, web) {
                                Ok(pair) => pair,
                                Err("no_app") if web => {
                                    reason = unavailable();
                                    return None;
                                }
                                Err(_) if waiting => return None,
                                Err("no_app") => {
                                    return Some(Err(("unavailable", "accessibility_unavailable")));
                                }
                                Err(_) => return Some(Err(("refused", "application_not_focused"))),
                            };
                        (
                            pid,
                            Selected::Personal {
                                candidate,
                                id: arg.to_owned(),
                                web,
                                dialog,
                            },
                        )
                    }
                };
                let key = (pid, window.dialog());
                if *provider.get_or_insert(key) != key {
                    return Some(Err(("refused", "window_changed")));
                }
                let result = window.scan(&self.desktop, pid, start, branch.as_deref());
                reason = match &result {
                    Ok(v) if v.controls.is_empty() => Some("no_visible_controls"),
                    Err(e @ ("window_changed" | "invalid_path")) => {
                        return Some(Err(("refused", *e)));
                    }
                    Err("no_app") => unavailable(),
                    Err(e) => Some(*e),
                    _ => None,
                };
                let page = result.ok().filter(|v| {
                    tree || diagnostic || start > 0 || v.truncated || !v.controls.is_empty()
                })?;
                let more_children = page.next_child;
                let mut controls = page.controls;
                let incomplete = page.truncated;
                let partial = filter_rows(&mut controls, incomplete, offset, |c| {
                    (op != "focused" || c.focused)
                        && (op != "wait" || c.enabled)
                        && filter.as_ref().is_none_or(|Query(_, role, name, ..)| {
                            (role == "*" || role == c.role || (role == "focused" && c.focused))
                                && matches_search(&c.name, search.as_deref())
                                && name.as_ref().is_none_or(|n| n == &c.name)
                        })
                });
                if waiting && controls.is_empty() {
                    if partial {
                        reason = Some("traversal_limit");
                    }
                    return None;
                }
                // Startup can move focus to a GTK child during the scan.
                // Discard that observation within the existing read deadline.
                match window.check(self, who, pid, editor) {
                    Err(STALE) => return None,
                    Err(error) => return Some(Err(error)),
                    Ok(()) => {}
                }
                Some(Ok((
                    pid,
                    window,
                    controls,
                    partial,
                    more_children,
                    page.counts,
                )))
            },
            "controls_not_ready",
        )
        .map_err(|e| {
            if let Backend::Private(ws) = &self.backend
                && let Ok(pid) = self.app_pid(who, arg)
                && Surface::status(ws, pid).0 == "background"
            {
                ("refused", "application_not_focused")
            } else if let Some(code) = reason {
                ("unavailable", code)
            } else {
                e
            }
        })??;
        validate()?;
        if diagnostic {
            return Ok(
                json!({"visited":counts[0],"excluded_scope":counts[1],"not_showing":counts[2],"unmapped":counts[3],"omitted_name":counts[4],"returned":controls.len(),"partial":partial||more_children.is_some()||controls.iter().any(|v|v.truncated)}),
            );
        }
        // Reuse the page we already read. Never scan an app just for decoration.
        let mut focused = controls.iter().filter(|c| c.focused);
        let bounds = focused
            .next()
            .filter(|_| focused.next().is_none())
            .and_then(|c| self.desktop.control_bounds(pid, c).ok());
        let explicit = op == "focused" || filter.as_ref().is_some_and(|q| q.1 == "focused");
        match &self.backend {
            Backend::Private(ws) if bounds.is_some() || explicit => {
                validate()?;
                owner.private_focus(ws, window.client_pid(pid), bounds);
            }
            Backend::Personal { seat, .. } => {
                if let Some((output, bounds)) = bounds.and_then(|b| seat.focus_marker(arg, web, b))
                {
                    validate()?;
                    owner.get()?.note_focus(output, bounds);
                } else if explicit {
                    owner.get()?.clear_gesture();
                }
            }
            _ => {}
        }
        if !web && matches!(op, "tree" | "controls" | "wait") {
            window.learn(self, who, arg, &controls, None);
        }
        let more = controls.len() > 64;
        let mut reply = self.publish_view(
            pid,
            window,
            editor,
            controls,
            filter.as_ref().is_some_and(|q| q.5),
            search.is_some(),
        )?;
        if let Some(path) = branch {
            reply["parent_path"] = json!(
                path.split_last().map(|(_, p)| p
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join("/"))
            );
        }
        if more {
            reply["next_offset"] = json!(if start == 0 {
                (offset + 64).to_string()
            } else {
                format!("{start}:{}", offset + 64)
            });
        } else if let Some(next) = more_children {
            reply["next_offset"] = json!(format!("{next}:0"));
        }
        if partial {
            reply["truncated"] = json!(true);
        }
        Ok(reply)
    }
}

// Nonempty matches already carry the truncation flag into publish_controls.
fn filter_rows<T>(
    rows: &mut Vec<T>,
    incomplete: bool,
    offset: usize,
    keep: impl FnMut(&T) -> bool,
) -> bool {
    rows.retain(keep);
    rows.drain(..offset.min(rows.len()));
    incomplete && rows.is_empty()
}

// The first number in a compound offset selects a slice of large containers.
// The second skips matches in that slice, after applying the original filters.
fn page_offset(value: &str) -> Option<(i32, usize)> {
    let (start, skip) = value.split_once(':').unwrap_or(("0", value));
    let start = start.parse::<i32>().ok()?;
    (start >= 0).then_some((start, skip.parse().ok()?))
}

#[cfg(test)]
mod tests;
fn parse_path(path: &str) -> Result<Vec<i32>> {
    let bad = ("refused", "invalid_path");
    if path.split('/').count() > 64 {
        return Err(bad);
    }
    path.split('/')
        .map(|v| v.parse::<i32>().ok().filter(|n| *n >= 0).ok_or(bad))
        .collect()
}
