//! Share control references across ordinary queries, waits and targeted inspection.
use super::*;

pub(in crate::workspace::agent) enum Selected {
    Private(Surface, bool),
    Personal { id: String, dialog: bool, web: bool },
}

impl Selected {
    pub(super) fn scan(
        &self,
        desktop: &bdesk::accessibility::Desktop,
        pid: u32,
        start: i32,
    ) -> std::result::Result<bdesk::accessibility::ControlPage, &'static str> {
        let web = matches!(
            self,
            Self::Private(_, true) | Self::Personal { web: true, .. }
        );
        desktop.control_page(pid, self.dialog(), web, start)
    }
    pub(super) fn dialog(&self) -> bool {
        match self {
            Self::Private(s, _) => s.dialog(),
            Self::Personal { dialog, .. } => *dialog,
        }
    }
    pub(super) fn check(
        &self,
        state: &DesktopState,
        who: &Session,
        pid: u32,
        editor: bool,
    ) -> Result<()> {
        match (self, &state.backend) {
            (Self::Private(s, web), Backend::Private(ws)) => {
                if *web && super::super::focus::single_client(ws, pid).is_none() {
                    return Err(STALE);
                }
                if editor {
                    s.editor(state, who, pid)?;
                } else if !state.apps.iter().any(|a| &a.owner == who && a.pid == pid) {
                    return Err(STALE);
                }
                (Surface::current(ws, pid) == Some(*s))
                    .then_some(())
                    .ok_or(STALE)
            }
            (Self::Personal { id, dialog, web }, Backend::Personal { seat, .. }) => {
                (seat.surface(&state.desktop, id, *web) == Ok((pid, *dialog)))
                    .then_some(())
                    .ok_or(STALE)
            }
            _ => Err(STALE),
        }
    }
}
#[derive(serde::Deserialize)]
struct Query(
    String,
    String,
    Option<String>,
    #[serde(default)] Option<String>,
);

impl Query {
    fn offset(&self) -> Option<(i32, usize)> {
        page_offset(self.3.as_deref().unwrap_or("0"))
    }
}

impl DesktopState {
    pub(super) fn discover(
        &mut self,
        who: &Session,
        op: &str,
        arg: &str,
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
        let editor = matches!(self.backend, Backend::Private(_)) && arg == "editor";
        let mut reason = None;
        let (pid, window, controls, partial, more_children) = wait(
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
                        if op == "web" && super::super::focus::single_client(ws, pid).is_none() {
                            return Some(Err(("refused", "ambiguous_window")));
                        }
                        (
                            pid,
                            Selected::Private(Surface::current(ws, pid)?, op == "web"),
                        )
                    }
                    Backend::Personal { seat, .. } => {
                        let (pid, dialog) = match seat.surface(&self.desktop, arg, op == "web") {
                            Ok(pair) => pair,
                            Err(_) if op == "wait" => return None,
                            Err("no_app") => {
                                return Some(Err(("unavailable", "accessibility_unavailable")));
                            }
                            Err(_) => return Some(Err(("refused", "application_not_focused"))),
                        };
                        (
                            pid,
                            Selected::Personal {
                                id: arg.to_owned(),
                                web: op == "web",
                                dialog,
                            },
                        )
                    }
                };
                let result = window.scan(&self.desktop, pid, start);
                reason = match &result {
                    Ok(v) if v.controls.is_empty() => Some("no_visible_controls"),
                    Err("no_app") => Some("accessibility_unavailable"),
                    Err(e) => Some(*e),
                    _ => None,
                };
                let page = result
                    .ok()
                    .filter(|v| start > 0 || v.truncated || !v.controls.is_empty())?;
                let more_children = page.more_children;
                let mut controls = page.controls;
                let incomplete = page.truncated;
                let partial = filter_rows(&mut controls, incomplete, offset, |c| {
                    (op != "focused" || c.focused)
                        && (op != "wait" || c.enabled)
                        && filter.as_ref().is_none_or(|Query(_, role, name, _)| {
                            (role == "*" || role == c.role)
                                && name.as_ref().is_none_or(|n| n == &c.name)
                        })
                });
                if op == "wait" && controls.is_empty() {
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
                Some(Ok((pid, window, controls, partial, more_children)))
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
        let more = controls.len() > 64;
        let mut reply = self.publish_controls(pid, window, editor, controls)?;
        if more {
            reply["next_offset"] = json!(if start == 0 {
                (offset + 64).to_string()
            } else {
                format!("{start}:{}", offset + 64)
            });
        } else if more_children {
            reply["next_offset"] = json!(format!("{}:0", start.saturating_add(64)));
        }
        if partial {
            reply["truncated"] = json!(true);
        }
        Ok(reply)
    }
    pub(super) fn publish_controls(
        &mut self,
        pid: u32,
        window: Selected,
        editor: bool,
        controls: Vec<Control>,
    ) -> Result<Value> {
        // Filter first so exact queries can still address later matches.
        let truncated = controls.len() > 64 || controls.iter().any(|c| c.truncated);
        let mut items = vec![];
        let mut rows = vec![];
        for control in controls.into_iter().take(64) {
            let reference = nonce().map_err(|e| ("unavailable", e))?;
            let mut row = json!({"ref":reference,"role":control.role,"name":control.name,"enabled":control.enabled,"checked":control.checked,"focused":control.focused});
            if let Some(v) = control.option_selectable() {
                row["can_choose"] = json!(v && control.enabled);
            }
            if let Some(v) = control.selected {
                row["selected"] = json!(v);
            }
            if let Some(v) = control.expanded {
                row["expanded"] = json!(v);
            }
            rows.push(row);
            items.push((reference, control));
        }
        let dialog = window.dialog();
        self.scan = Some(Scan::Controls {
            pid,
            window,
            editor,
            items,
        });
        let mut reply = json!({"controls":rows,"surface":if dialog { "dialog" } else { "window" }});
        if truncated {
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

#[test]
fn filtered_empty_result_keeps_the_scan_limit() {
    let mut rows: Vec<_> = (0..64).collect();
    let partial = filter_rows(&mut rows, true, 0, |n| *n == 64);
    assert!(rows.is_empty() && partial);
}

#[test]
fn pages_follow_matching_rows_and_rescan_after_shrink() {
    let mut rows: Vec<_> = (0..140).collect();
    assert!(!filter_rows(&mut rows, false, 64, |n| n % 2 == 1));
    assert_eq!(rows, [129, 131, 133, 135, 137, 139]);
    assert!(filter_rows(&mut rows, true, 64, |_| true));
    assert!(rows.is_empty());
}

// The first number in a compound offset selects a slice of large containers.
// The second skips matches in that slice, after applying the original filters.
fn page_offset(value: &str) -> Option<(i32, usize)> {
    let (start, skip) = value.split_once(':').unwrap_or(("0", value));
    let start = start.parse::<i32>().ok()?;
    (start >= 0).then_some((start, skip.parse().ok()?))
}

#[test]
fn offsets_reject_bad_indices() {
    assert_eq!(page_offset("64"), Some((0, 64)));
    assert_eq!(page_offset("128:64"), Some((128, 64)));
    for bad in ["-1:0", "64:", "x", "64:0:1", "2147483648:0"] {
        assert_eq!(page_offset(bad), None);
    }
}

#[test]
fn legacy_filter_starts_at_the_first_page() {
    let q: Query = serde_json::from_str(r#"["target","button",null]"#).unwrap();
    assert_eq!(q.offset(), Some((0, 0)));
}
