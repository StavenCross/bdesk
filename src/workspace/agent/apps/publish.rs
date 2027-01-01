//! Issue fresh references for just the rows in this observation.
use super::*;
use discovery::Selected;
impl DesktopState {
    pub(super) fn publish_controls(
        &mut self,
        pid: u32,
        window: Selected,
        editor: bool,
        controls: Vec<Control>,
    ) -> Result<Value> {
        self.publish_view(pid, window, editor, controls, false, false)
    }
    pub(super) fn publish_view(
        &mut self,
        pid: u32,
        window: Selected,
        editor: bool,
        controls: Vec<Control>,
        compact: bool,
        search: bool,
    ) -> Result<Value> {
        let groups = (compact || search).then(|| self.desktop.groups(&controls));
        // Filter first so exact queries can still address later matches.
        let truncated = controls.len() > 64 || controls.iter().any(|c| c.truncated);
        let mut items = vec![];
        let mut rows = vec![];
        let mut shortened = false;
        for control in controls.into_iter().take(64) {
            let reference = if control.path_only {
                None
            } else if compact {
                Some(
                    getrandom::u64()
                        .map_err(|_| ("unavailable", "random_unavailable"))?
                        .to_string(),
                )
            } else {
                Some(nonce().map_err(|e| ("unavailable", e))?)
            };
            let name = &control.name[..control.name.floor_char_boundary(100)];
            let mut row = json!({"ref":reference,"role":control.role,"name":name,"enabled":control.enabled,"checked":control.checked,"focused":control.focused});
            if let Some(interfaces) = self.desktop.editor_interfaces(&control) {
                row["interfaces"] = json!(interfaces);
            }
            if let Some(path) = &control.branch {
                row["path"] = json!(
                    path.iter()
                        .map(i32::to_string)
                        .collect::<Vec<_>>()
                        .join("/")
                );
                row["role_id"] = json!(control.role_id());
                row["native_role"] = json!(control.native_role);
            }
            if (name.is_empty() || control.role == "unknown")
                && let Some(description) = self.desktop.description(&control)
            {
                row["description"] = json!(&description[..description.floor_char_boundary(160)]);
                if description.len() > 160 {
                    row["description_truncated"] = json!(true);
                }
            }
            if name.len() != control.name.len() {
                shortened |= reference.is_some();
                row["name_truncated"] = json!(true);
            }
            if let Some(v) = control.option_selectable() {
                row["can_choose"] = json!(v && control.enabled);
            }
            if let Some(v) = control.selected {
                row["selected"] = json!(v);
            }
            if let Some(v) = control.expanded {
                row["expanded"] = json!(v);
            }
            if control.mixed {
                row["mixed"] = json!(true);
            }
            if let Some(groups) = &groups
                && let Some(group) = &groups[rows.len()]
                && group != name
            {
                row["group"] = json!(group);
            }
            if compact {
                let state = row.as_object_mut().unwrap();
                for k in ["ref", "name", "role"] {
                    state.remove(k);
                }
                if control.enabled {
                    state.remove("enabled");
                }
                if !control.focused {
                    state.remove("focused");
                }
                if control.mixed
                    || (!control.checked
                        && !matches!(control.role, "checkbox" | "toggle" | "radio"))
                {
                    state.remove("checked");
                }
                let mut parts = vec![json!(reference), json!(control.role), json!(name)];
                if !state.is_empty() {
                    parts.push(row);
                }
                row = Value::Array(parts);
            }
            rows.push(row);
            if let Some(reference) = reference {
                items.push((reference, control));
            }
        }
        let dialog = window.dialog();
        self.scan = Some(Scan::Controls {
            pid,
            window,
            editor,
            items,
        });
        let mut reply = json!({"controls":rows,"surface":if dialog { "dialog" } else { "window" }});
        if compact {
            reply["columns"] = json!(["ref", "role", "name", "attributes?"]);
        }
        if shortened {
            reply["detail_hint"] = json!(
                "name_truncated marks a preview. Inspect its ref for native.name, or plan a unique search followed by inspect with target previous."
            );
        }
        if truncated {
            reply["truncated"] = json!(true);
        }
        Ok(reply)
    }
}
pub(in crate::workspace::agent) enum Scan {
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

// Focus may move between widgets, but the provider and top-level surface must stay put.
#[derive(PartialEq, Copy, Clone)]
pub(in crate::workspace::agent) enum Binding {
    Private {
        peer: u32,
        client: u32,
        window: (u32, u32),
    },
    Personal {
        peer: u32,
        dialog: bool,
    },
}
impl Selected {
    pub(super) fn binding(&self, peer: u32) -> Binding {
        match self {
            Self::Private(s, _, client) => Binding::Private {
                peer,
                client: *client,
                window: s.identity(),
            },
            Self::Personal { dialog, .. } => Binding::Personal {
                peer,
                dialog: *dialog,
            },
        }
    }
}
impl Scan {
    pub(in crate::workspace::agent) fn binding(&self) -> Option<Binding> {
        match self {
            Self::Controls { pid, window, .. } => Some(window.binding(*pid)),
            _ => None,
        }
    }
}
