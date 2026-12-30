//! Inspect the selected control without expanding ordinary discovery.
use super::*;
impl Desktop {
    pub(super) fn press_action(&self, action: &Proxy<'_>) -> Result<usize> {
        press_index(&self.action_list(action)?)
    }

    // Chromium leaves localized names blank in GetActions. GetName
    // exposes the actual action without guessing at an index.
    pub(super) fn action_list(&self, action: &Proxy<'_>) -> Result<Vec<(String, String, String)>> {
        let mut actions: Vec<(String, String, String)> =
            action.call("GetActions", &()).map_err(|_| "actions")?;
        if actions.len() <= 16 {
            for (index, (name, _, _)) in actions.iter_mut().enumerate() {
                if name.is_empty() {
                    *name = action.call("GetName", &(index as i32,)).unwrap_or_default();
                }
            }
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
        let mut controls = self.scan_controls(pid, dialog, target.web)?;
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
                .and_then(|action| self.press_action(&action))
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
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let action = self.interface(object, "org.a11y.atspi.Action")?;
        let index = self.press_action(&action)?;
        before()?;
        let accepted: bool = action
            .call("DoAction", &(index as i32,))
            .map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("declined")
    }
}
