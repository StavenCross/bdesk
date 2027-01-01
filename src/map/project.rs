//! Store native command names, never field contents, descriptions or arbitrary text nodes.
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
    "menu",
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
    "tab",
    "container",
    "window",
    "dialog",
    "toolbar",
    "menu",
];
// Some providers reflect the current value in an editor or combo box name.
// Keep those roles anonymous, even when the name looks like a useful caption.
pub(super) fn allowed(role: &str, name: &str) -> bool {
    matches!(
        role,
        "menu" | "menu item" | "button" | "tab" | "toggle" | "radio" | "checkbox"
    ) && !name.trim().is_empty()
        && name.len() <= 160
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}
pub(super) fn shortcut(index: usize, inspected: Option<&Value>) -> Option<String> {
    inspected
        .filter(|_| index == 0)?
        .get("shortcut")?
        .as_str()
        .map(str::to_owned)
}
pub(super) fn valid(i: &Item) -> bool {
    i.ancestors.len() <= 8
        && i.ancestors.iter().all(|s| allowed("menu", s))
        && matches!(i.surface.as_str(), "window" | "dialog")
        && PARENTS.contains(&i.parent.as_str())
        && ROLES.contains(&i.role.as_str())
        && i.label.as_ref().is_none_or(|s| allowed(&i.role, s))
        && i.shortcut.as_ref().is_none_or(|s| {
            i.label.is_some()
                && s.len() <= 64
                && !s.trim().is_empty()
                && !s
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        })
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
    Some(match c.map_parent.as_ref()?.0 {
        37 => "tab",
        34 => "menu bar",
        38 => "tab list",
        16 => "dialog",
        23 | 69 => "window",
        63 => "toolbar",
        33 | 35 | 41 => "menu",
        20 | 39 | 22 | 30 | 53 => "container",
        _ => return None,
    })
}
pub(super) fn learning_rows<T>(rows: &[T]) -> &[T] {
    &rows[..rows.len().min(250)]
}
pub fn observe(
    id: impl FnOnce() -> Option<String>,
    dialog: bool,
    controls: &[Control],
    inspected: Option<&Value>,
    hidden: Vec<(String, &str, String)>,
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
    for (index, c) in learning_rows(controls).iter().enumerate() {
        if !ROLES.contains(&c.role) {
            continue;
        }
        let Some(parent) = parent(c) else { continue };
        let actions = actions(index, inspected);
        let label = allowed(c.role, &c.name).then(|| c.name.clone());
        let item = Item {
            role: c.role.into(),
            shortcut: label.as_ref().and_then(|_| shortcut(index, inspected)),
            label,
            surface: if dialog { "dialog" } else { "window" }.into(),
            parent: parent.into(),
            ancestors: c
                .map_parent
                .as_ref()
                .map(|(_, a)| a.as_ref().clone())
                .unwrap_or_default(),
            locale: locale.clone(),
            day,
            actions,
        };
        if !items.contains(&item) {
            items.push(item)
        }
    }
    for (heading, role, label) in hidden
        .into_iter()
        .take(250usize.saturating_sub(controls.len()))
    {
        if allowed("menu", &heading) && allowed(role, &label) {
            items.push(Item {
                role: role.into(),
                label: Some(label),
                parent: "menu".into(),
                ancestors: vec![heading],
                surface: if dialog { "dialog" } else { "window" }.into(),
                locale: locale.clone(),
                day,
                shortcut: None,
                actions: vec![],
            });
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
