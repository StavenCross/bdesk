//! Inspect the selected control without expanding ordinary discovery.
use super::*;
// Some providers put a three-part key binding in the action name slot.
pub(super) fn needs_action_name(name: &str) -> bool {
    name.is_empty() || name.split(';').count() == 3
}

impl Desktop {
    pub(super) fn press_action(&self, action: &Proxy<'_>, role: &str) -> Result<usize> {
        let actions = self.action_list(action)?;
        if role == "toggle"
            && actions.len() == 1
            && action
                .call::<_, _, String>("GetName", &(0i32,))
                .is_ok_and(|v| v == "toggle")
        {
            return Ok(0);
        }
        press_index(&actions)
    }

    // Chromium leaves localized names blank in GetActions. GetName
    // exposes the actual action without guessing at an index.
    pub(super) fn action_list(&self, action: &Proxy<'_>) -> Result<Vec<(String, String, String)>> {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut actions: Vec<(String, String, String)> =
            action.call("GetActions", &()).map_err(|_| "actions")?;
        if actions.len() > 256 {
            return Err("actions_unavailable");
        }
        for (index, (name, _, _)) in actions.iter_mut().enumerate() {
            if needs_action_name(name) {
                if std::time::Instant::now() >= deadline {
                    return Err("actions_unavailable");
                }
                *name = action.call("GetName", &(index as i32,)).unwrap_or_default();
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err("actions_unavailable");
        }
        Ok(actions)
    }

    /// Return the current target first and up to four spatial neighbors.
    /// Geometry and action queries are deliberately off the ordinary scan path.
    pub fn inspect(
        &self,
        pid: u32,
        dialog: bool,
        target: &Control,
    ) -> Result<(Vec<Control>, Vec<&'static str>)> {
        let mut controls = self.rescan(pid, dialog, target)?.controls;
        let index = controls
            .iter()
            .position(|c| c.same_control(target))
            .ok_or("control_changed")?;
        let current = controls.swap_remove(index);
        let mut actions = Vec::new();
        if current.enabled {
            if matches!(
                current.role,
                "label"
                    | "heading"
                    | "text"
                    | "table cell"
                    | "table row"
                    | "tree item"
                    | "list item"
                    | "combo box"
            ) {
                actions.push("read");
            }
            if current.role == "entry" {
                actions.extend(["read", "select", "type", "insert", "append"]);
            } else if self
                .interface(&current.object, "org.a11y.atspi.Action")
                .and_then(|action| self.press_action(&action, current.role))
                .is_ok()
            {
                actions.push("press");
            }
        }
        let mut nearby = Vec::new();
        if let Ok(bounds) = self.extents(&current) {
            if current.enabled {
                actions.extend([
                    "hover",
                    "click",
                    "double-click",
                    "right-click",
                    "scroll-up",
                    "scroll-down",
                ]);
            }
            let center = |(x, y, w, h): (i32, i32, i32, i32)| {
                (
                    i64::from(x) * 2 + i64::from(w),
                    i64::from(y) * 2 + i64::from(h),
                )
            };
            let (x, y) = center(bounds);
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            for c in controls {
                if std::time::Instant::now() > deadline {
                    break;
                }
                if let Ok(area) = self.extents(&c) {
                    let (a, b) = center(area);
                    nearby.push((x.abs_diff(a) + y.abs_diff(b), c));
                }
            }
            nearby.sort_by_key(|(distance, _)| *distance);
        }
        let mut result = vec![current];
        result.extend(nearby.into_iter().take(4).map(|(_, c)| c));
        Ok((result, actions))
    }
    pub(in crate::accessibility) fn press_object(
        &self,
        object: &Object,
        role: &str,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let action = self.interface(object, "org.a11y.atspi.Action")?;
        let index = self.press_action(&action, role)?;
        before()?;
        let accepted: bool = action
            .call("DoAction", &(index as i32,))
            .map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("declined")
    }
}

pub(super) fn press_index(actions: &[(String, String, String)]) -> Result<usize> {
    // Qt Quick can advertise one trigger twice around its focus action.
    // Match the complete records and dispatch only the first index.
    if let [first, focus, last] = actions
        && first == last
        && first.0 == "Press"
        && focus.0 == "Set Focus"
    {
        return Ok(0);
    }
    let mut presses = actions.iter().enumerate().filter(|(_, a)| {
        matches!(
            a.0.as_str(),
            "Press" | "press" | "click" | "Click" | "Tap" | "check" | "uncheck"
        )
    });
    let (index, _) = presses.next().ok_or("missing_press")?;
    if presses.next().is_some() {
        return Err("ambiguous_action");
    }
    Ok(index)
}

#[test]
fn accept_only_one_recognized_button_action() {
    let action = |name: &str| (name.to_owned(), String::new(), String::new());
    assert_eq!(press_index(&[action("Open Menu"), action("Click")]), Ok(1));
    assert_eq!(press_index(&[action("Hold")]), Err("missing_press"));
    assert_eq!(
        press_index(&[action("Press"), action("Click")]),
        Err("ambiguous_action")
    );
}

#[test]
fn flutter_tap_is_distinct_from_focus() {
    let action = |name: &str| (name.to_owned(), String::new(), String::new());
    assert_eq!(press_index(&[action("Tap"), action("Focus")]), Ok(0));
    assert_eq!(
        press_index(&[action("Tap"), action("Click")]),
        Err("ambiguous_action")
    );
}
