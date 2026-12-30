//! Bounded semantic discovery for the selected process only. Skip documents,
//! password fields and hidden branches. Never cache entry contents.
mod entry;
use super::*;
pub(super) const VISIBLE: u32 = (1 << 25) | (1 << 30);
const ENABLED: u32 = 1 << 8;
const ACTIVE: u32 = 1 << 1;

#[derive(PartialEq)]
pub struct Control {
    object: Object,
    window: Object,
    pub role: &'static str,
    pub name: String,
    pub enabled: bool,
    pub checked: bool,
    pub focused: bool,
}
fn flags(element: &Proxy<'_>) -> Result<u32> {
    let states: Vec<u32> = element.call("GetState", &()).map_err(|_| EXPIRED)?;
    states.first().copied().ok_or(EXPIRED)
}
fn role(element: &Proxy<'_>) -> Result<u32> {
    element.call("GetRole", &()).map_err(|_| EXPIRED)
}
fn children(element: &Proxy<'_>) -> Result<Vec<Object>> {
    element.call("GetChildren", &()).map_err(|_| EXPIRED)
}
fn kind(role: u32) -> Option<&'static str> {
    Some(match role {
        7 | 8 => "checkbox",
        26 => "icon",
        33 => "menu",
        35 => "menu item",
        37 => "tab",
        43 | 129 => "button",
        44 | 45 => "radio",
        62 => "toggle",
        61 | 79 => "entry",
        _ => return None,
    })
}
impl Desktop {
    fn active_frame(&self, pid: u32) -> Result<Object> {
        let app = self.application(pid, None)?;
        let mut active = None;
        for frame in children(&self.interface(&app, API)?)? {
            if frame.0 != app.0 {
                return Err("different_app");
            }
            let element = self.interface(&frame, API)?;
            let state = flags(&element)?;
            if state & (VISIBLE | ACTIVE) == VISIBLE | ACTIVE {
                if active.is_some() {
                    return Err("ambiguous_window");
                }
                active = Some(frame.clone());
            } else if state & (VISIBLE | 1 << 16) == VISIBLE | 1 << 16 {
                return Err("modal_window");
            }
        }
        active.ok_or("active_window_required")
    }
    /// Match the foreground accessibility frame to a selected compositor window.
    pub fn active_surface(&self, pid: u32) -> Result<(String, bool)> {
        let frame = self.active_frame(pid)?;
        let dialog = matches!(role(&self.interface(&frame, API)?)?, 2 | 16 | 19);
        Ok((self.name(&frame)?, dialog))
    }
    pub fn controls(&self, pid: u32) -> Result<Vec<Control>> {
        self.controls_on(pid, false)
    }
    pub fn controls_on(&self, pid: u32, dialog: bool) -> Result<Vec<Control>> {
        let window = self.active_frame(pid)?;
        // AT-SPI alert, dialog and file chooser must agree with the native surface.
        if matches!(role(&self.interface(&window, API)?)?, 2 | 16 | 19) != dialog {
            return Err("surface_changed");
        }
        let mut todo = VecDeque::from([window.clone()]);
        let mut found = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        for _ in 0..512 {
            let Some(node) = todo.pop_front() else {
                if self.active_frame(pid)? != window {
                    return Err("window_changed");
                }
                return Ok(found);
            };
            if node.0 != window.0 {
                return Err("different_app");
            }
            if std::time::Instant::now() > deadline {
                return Err("traversal_limit");
            }
            let element = self.interface(&node, API)?;
            let r = role(&element)?;
            if matches!(r, 40 | 82 | 94) {
                continue;
            }
            let state = flags(&element)?;
            if state & VISIBLE != VISIBLE {
                continue;
            }
            if matches!(r, 61 | 79) && !entry::editable(state) {
                continue;
            }
            if let Some(role) = kind(r) {
                let name = self.control_name(&node, role)?;
                if (role == "entry" || !name.is_empty())
                    && name.len() <= 100
                    && !name.chars().any(char::is_control)
                {
                    found.push(Control {
                        object: node.clone(),
                        window: window.clone(),
                        role,
                        name,
                        enabled: state & ENABLED != 0,
                        checked: state & (1 << 4) != 0,
                        focused: state & (1 << 12) != 0,
                    });
                }
            }
            if !matches!(r, 61 | 79) {
                todo.extend(children(&element)?);
            }
        }
        Err("traversal_limit")
    }
}

impl Control {
    pub fn same_control(&self, other: &Self) -> bool {
        self.object == other.object
            && self.window == other.window
            && self.role == other.role
            && self.name == other.name
    }
}
impl Desktop {
    fn confirmed(&self, pid: u32, control: &Control) -> Result<()> {
        if !control.enabled
            || self.active_frame(pid)? != control.window
            || self.pid(&control.object.0)? != pid
        {
            return Err("control_changed");
        }
        let element = self.interface(&control.object, API)?;
        let state = flags(&element)?;
        if state & (VISIBLE | ENABLED) != VISIBLE | ENABLED
            || (state & (1 << 4) != 0) != control.checked
            || kind(role(&element)?) != Some(control.role)
            || (control.role == "entry" && !entry::editable(state))
            || self.control_name(&control.object, control.role)? != control.name
        {
            return Err("control_changed");
        }
        Ok(())
    }
    /// Ask the toolkit for keyboard focus within the selected foreground window.
    pub fn focus_control(
        &self,
        pid: u32,
        control: &Control,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let component = self.interface(&control.object, "org.a11y.atspi.Component")?;
        self.confirmed(pid, control)?;
        // Some toolkits decline GrabFocus even when the field already has it.
        let focused = flags(&self.interface(&control.object, API)?)? & (1 << 12) != 0;
        before()?;
        if focused {
            return Ok(());
        }
        let accepted: bool = component.call("GrabFocus", &()).map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("declined")
    }
    pub fn control_bounds(&self, pid: u32, control: &Control) -> Result<(i32, i32, i32, i32)> {
        self.confirmed(pid, control)?;
        self.extents(control)
    }
    fn extents(&self, control: &Control) -> Result<(i32, i32, i32, i32)> {
        let bounds: (i32, i32, i32, i32) = self
            .interface(&control.object, "org.a11y.atspi.Component")?
            .call("GetExtents", &(0u32,))
            .map_err(|_| "no_control_geometry")?;
        if bounds.2 <= 0 || bounds.3 <= 0 {
            return Err("no_control_geometry");
        }
        Ok(bounds)
    }
    /// AT-SPI can label an unfocused Qt frame active. The caller must check
    /// native window focus and live permission immediately before dispatch.
    pub fn press(
        &self,
        pid: u32,
        control: &Control,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if control.role == "entry" {
            return Err("missing_press");
        }
        self.confirmed(pid, control)?;
        self.press_object(&control.object, || {
            self.confirmed(pid, control)?;
            before()
        })
    }
    fn press_action(&self, action: &Proxy<'_>) -> Result<usize> {
        let actions: Vec<(String, String, String)> =
            action.call("GetActions", &()).map_err(|_| "actions")?;
        press_index(&actions)
    }

    /// Return the current target first and up to four spatial neighbors.
    /// Geometry and action queries are deliberately off the ordinary scan path.
    pub fn inspect(
        &self,
        pid: u32,
        dialog: bool,
        target: &Control,
    ) -> Result<(Vec<Control>, Vec<&'static str>)> {
        let mut controls = self.controls_on(pid, dialog)?;
        let index = controls
            .iter()
            .position(|c| c.same_control(target))
            .ok_or("control_changed")?;
        let current = controls.swap_remove(index);
        let mut actions = Vec::new();
        if current.enabled {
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
    pub(super) fn press_object(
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
