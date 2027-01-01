//! Discover native provider capabilities on demand, without guessing a widget's behavior.
use super::*;
use serde_json::{Value, json};
type Action = (String, String, String);

#[derive(Clone, PartialEq)]
pub(super) struct Inspected {
    list: Vec<Action>,
    offset: usize,
}

pub(super) fn on_page(list: &[Action], name: &str, offset: usize) -> Result<i32> {
    let index = unique(list, name)?;
    (offset..offset.saturating_add(16))
        .contains(&(index as usize))
        .then_some(index)
        .ok_or("missing_action")
}

pub(super) fn unique(list: &[Action], name: &str) -> Result<i32> {
    if name.len() > 256 || name.is_empty() || name.chars().any(char::is_control) {
        return Err("missing_action");
    }
    let mut hits = list.iter().enumerate().filter(|(_, a)| a.0 == name);
    let (i, _) = hits.next().ok_or("missing_action")?;
    if hits.next().is_some() {
        return Err("ambiguous_action");
    }
    i32::try_from(i).map_err(|_| "invalid_action")
}

impl Control {
    pub fn role_id(&self) -> u32 {
        self.native_id
    }
}
impl Desktop {
    // Only read direct parents already visited by the visible traversal.
    pub fn groups(&self, rows: &[Control]) -> Vec<Option<String>> {
        let mut names = std::collections::HashMap::new();
        rows.iter()
            .take(64)
            .map(|c| {
                let p = c.parent.as_ref()?;
                if p == &c.window
                    || p.0 != c.window.0
                    || c.bridge.as_ref().is_some_and(|b| p == &b[1])
                {
                    return None;
                }
                names
                    .entry(p)
                    .or_insert_with(|| {
                        self.name(p)
                            .ok()
                            .filter(|s| !s.is_empty())
                            .map(|s| s.chars().take(64).collect::<String>())
                    })
                    .clone()
            })
            .collect()
    }

    pub(super) fn branch_page(&self, node: &Object, start: i32) -> Result<(Vec<Object>, bool)> {
        let (mut rows, more, large) = collection::batch(self, node, 64, start)?;
        if !large {
            rows.drain(..(start as usize).min(rows.len()));
        }
        Ok((rows, more))
    }
    pub(super) fn rescan(&self, pid: u32, dialog: bool, c: &Control) -> Result<ControlPage> {
        let parent = c
            .branch
            .as_deref()
            .and_then(|p| p.split_last().map(|(_, rest)| rest));
        self.explore(pid, dialog, c.web, c.child_start, parent)
    }

    // Descriptions are provider hints, never a replacement for the exact name.
    pub fn description(&self, c: &Control) -> Option<String> {
        if c.path_only {
            return None;
        }
        let text = self.accessible_string(&c.object, "Description").ok()?;
        (!text.trim().is_empty() && text != c.name).then_some(text)
    }

    // Follow relationship edges only to visible controls on this page.
    pub fn describe(
        &self,
        c: &mut Control,
        actions: &mut Vec<&'static str>,
        offset: usize,
        pid: u32,
        dialog: bool,
    ) -> Result<Value> {
        let advertised = self.actions(c);
        let mut out = self.control_details(c, actions, advertised.as_ref().unwrap_or(&Vec::new()));
        if let Some(parent) = self.groups(std::slice::from_ref(c)).pop().flatten() {
            out["parent"] = json!(parent);
        }
        let p = self.interface(&c.object, API)?;
        out["role_id"] = json!(c.native_id);
        out["role_name"] = json!(
            p.call::<_, _, String>("GetRoleName", &())
                .ok()
                .filter(|s| s.len() <= 100)
        );
        if let Some(description) = self.description(c) {
            out["description"] = json!(&description[..description.floor_char_boundary(1024)]);
            if description.len() > 1024 {
                out["description_truncated"] = json!(true);
            }
        }
        if c.name.len() > 100 {
            out["name"] = json!(c.name.chars().take(1024).collect::<String>());
            out["name_truncated"] = json!(c.name.chars().count() > 1024);
        }
        let interfaces = p.call::<_, _, Vec<String>>("GetInterfaces", &()).ok();
        if let Some(ref names) = interfaces {
            out["interfaces"] = json!(
                names
                    .iter()
                    .filter_map(|n| n.strip_prefix("org.a11y.atspi."))
                    .take(24)
                    .collect::<Vec<_>>()
            );
        }
        let relationships: Vec<(u32, Vec<Object>)> =
            p.call("GetRelationSet", &()).unwrap_or_default();
        if !relationships.is_empty() {
            let page = self.rescan(pid, dialog, c)?;
            let mut links = vec![];
            for (kind, targets) in relationships {
                let label = match kind {
                    2 => "labelled_by",
                    4 => "controlled_by",
                    5 => "member_of",
                    18 => "described_by",
                    _ => continue,
                };
                for target in targets {
                    if let Some(peer) = page.controls.iter().find(|item| item.object == target) {
                        links.push(json!({"relation":label,"role":peer.role,"name":&peer.name[..peer.name.floor_char_boundary(100)]}));
                    }
                    if links.len() == 16 {
                        break;
                    }
                }
                if links.len() == 16 {
                    break;
                }
            }
            out["relationships"] = json!(links);
        }
        match advertised {
            Ok(list) => {
                let names: Vec<_> = list
                    .iter()
                    .skip(offset)
                    .take(16)
                    .map(|a| a.0.as_str())
                    .filter(|n| n.len() <= 256 && !n.chars().any(char::is_control))
                    .collect();
                out["advertised"] = json!(names);
                // AT-SPI key bindings can include mnemonic;menu sequence;accelerator.
                // Return only the primary action's accelerator, never a description.
                if offset == 0
                    && let Some((_, _, keys)) = list.first()
                    && let Some(key) = accelerator(keys)
                {
                    out["shortcut"] = json!(key);
                }
                if offset.saturating_add(16) < list.len() {
                    out["next_action_offset"] = json!((offset + 16).to_string());
                }
                if c.enabled && names.iter().any(|name| unique(&list, name).is_ok()) {
                    actions.push("invoke");
                    c.inspected = Some(Inspected { list, offset });
                }
            }
            Err(_) => {
                out["advertised"] = json!([]);
                out["action_status"] = json!(if interfaces
                    .is_some_and(|v| !v.iter().any(|s| s == "org.a11y.atspi.Action"))
                {
                    "unsupported"
                } else {
                    "unavailable"
                })
            }
        }
        Ok(out)
    }

    // A Plan inspects the exact action page internally. Dispatch checks it again.
    pub fn prepare_invocation(&self, c: &mut Control, name: &str) -> Result<()> {
        let list = self.actions(c)?;
        let offset = unique(&list, name)? as usize / 16 * 16;
        c.inspected = Some(Inspected { list, offset });
        Ok(())
    }

    pub fn invoke_action(
        &self,
        pid: u32,
        dialog: bool,
        c: &Control,
        name: &str,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        let observed = c.inspected.as_ref().ok_or("inspect_required")?;
        let index = on_page(&observed.list, name, observed.offset)?;
        if !self
            .rescan(pid, dialog, c)?
            .controls
            .iter()
            .any(|v| v.same_control(c) && v.enabled)
        {
            return Err("control_changed");
        }
        self.confirmed(pid, c)?;
        let proxy = self.interface(&c.object, "org.a11y.atspi.Action")?;
        if self.action_list(&proxy)? != observed.list {
            return Err("actions_changed");
        }
        before()?;
        if std::time::Instant::now() >= deadline {
            return Err("actions_unavailable");
        }
        let accepted: bool = proxy.call("DoAction", &(index,)).map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("declined")
    }
}

// Providers may also return a plain accelerator instead of the three fields.
fn accelerator(keys: &str) -> Option<&str> {
    let key = keys.rsplit(';').next()?.trim();
    (!key.is_empty()
        && key.len() <= 64
        && !key
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')))
    .then_some(key)
}
#[test]
fn only_advertised_accelerators_are_returned() {
    assert_eq!(accelerator("F;Alt+F;Ctrl+N"), Some("Ctrl+N"));
    assert_eq!(accelerator("Ctrl++"), Some("Ctrl++"));
    for value in [
        "F;Alt+F;",
        "",
        "bad\nkey",
        "a\u{2028}b",
        "b\u{2029}c",
        &"x".repeat(65),
    ] {
        assert!(accelerator(value).is_none());
    }
}
