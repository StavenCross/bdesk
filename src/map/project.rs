//! Project only semantic kinds and fixed command families. UI strings never reach serialization.
use super::*;
use bdesk::accessibility::Control;
const ROLES: &[&str] = &[
    "button",
    "radio",
    "tab",
    "entry",
    "checkbox",
    "toggle",
    "menu item",
    "slider",
    "spin button",
    "combo box",
];
const ACTIONS: &[&str] = &[
    "press",
    "click",
    "activate",
    "show menu",
    "toggle",
    "expand",
    "collapse",
];
const PARENTS: &[&str] = &[
    "menu bar",
    "tab list",
    "container",
    "window",
    "dialog",
    "toolbar",
    "menu",
];
// A single matching word is insufficient. Require the related commands on the same parent.
const GROUPS: &[(&str, &str, &[&str])] = &[
    ("menu bar", "menu item", &["File", "Edit", "View"]),
    ("menu bar", "menu item", &["Tools", "Settings", "Help"]),
    ("tab list", "tab", &["Contents", "Properties"]),
    ("container", "radio", &["Normal", "Symbolic"]),
    ("container", "button", &["Edit", "Apply"]),
    ("container", "button", &["OK", "Cancel"]),
    ("container", "button", &["Back", "Next"]),
    ("container", "button", &["Open", "Cancel"]),
];
pub(super) fn allowed(parent: &str, role: &str, name: &str) -> bool {
    GROUPS
        .iter()
        .any(|(p, r, names)| parent == *p && role == *r && names.contains(&name))
}
pub(super) fn valid(i: &Item) -> bool {
    matches!(i.surface.as_str(), "window" | "dialog")
        && PARENTS.contains(&i.parent.as_str())
        && ROLES.contains(&i.role.as_str())
        && i.label
            .as_ref()
            .is_none_or(|s| allowed(&i.parent, &i.role, s))
        && locale_code(&i.locale)
        && i.actions.len() <= ACTIONS.len()
        && i.actions.iter().all(|s| ACTIONS.contains(&s.as_str()))
}
fn locale_code(s: &str) -> bool {
    s == "C" || s == "und" || s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase())
}
fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .and_then(|s| {
            s.split(['_', '.', '-'])
                .next()
                .filter(|s| locale_code(s))
                .map(String::from)
        })
        .unwrap_or_else(|| "und".into())
}
fn parent(c: &Control) -> Option<&'static str> {
    if c.path_only {
        return None;
    }
    Some(match c.map_parent? {
        34 => "menu bar",
        38 => "tab list",
        16 => "dialog",
        23 | 69 => "window",
        63 => "toolbar",
        33 | 41 => "menu",
        20 | 39 | 22 | 30 | 53 => "container",
        _ => return None,
    })
}
fn label(c: &Control, rows: &[Control], parent: &str) -> Option<String> {
    for &(p, r, names) in GROUPS {
        if p == parent
            && r == c.role
            && let Some(&word) = names.iter().find(|s| **s == c.name)
            && names.iter().all(|s| {
                rows.iter()
                    .any(|v| v.role == r && v.name == *s && v.siblings(c))
            })
        {
            return Some(word.into());
        }
    }
    None
}
pub fn observe(
    id: impl FnOnce() -> Option<String>,
    dialog: bool,
    controls: &[Control],
    inspected: Option<&Value>,
) {
    let Ok(p) = root() else { return };
    if !store::enabled(&p) {
        return;
    }
    let Some(id) = id() else { return };
    let day = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
        / 86400;
    let locale = locale();
    let mut items = vec![];
    for (index, c) in controls.iter().take(64).enumerate() {
        if !ROLES.contains(&c.role) {
            continue;
        }
        let Some(parent) = parent(c) else { continue };
        let actions = actions(index, inspected);
        let item = Item {
            role: c.role.into(),
            label: label(c, controls, parent),
            surface: if dialog { "dialog" } else { "window" }.into(),
            parent: parent.into(),
            locale: locale.clone(),
            day,
            actions,
        };
        if !items.contains(&item) {
            items.push(item)
        }
    }
    let _ = store::learn(&p, &id, &items);
}

// Inspect returns the target first and nearby controls after it. Filtering
// must not transfer the target's capabilities to an eligible neighbor.
pub(super) fn actions(index: usize, inspected: Option<&Value>) -> Vec<String> {
    inspected
        .filter(|_| index == 0)
        .and_then(|v| v["advertised"].as_array())
        .map(|a| {
            ACTIONS
                .iter()
                .filter(|s| {
                    a.iter()
                        .any(|v| v.as_str().is_some_and(|v| v.eq_ignore_ascii_case(s)))
                })
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}
