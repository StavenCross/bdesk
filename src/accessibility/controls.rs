//! Bounded semantic discovery for the selected process only. Ordinary scans skip documents,
//! password fields and hidden branches. Never cache entry contents.
mod collection;
mod entry;
mod options;
use collection::bounded;
mod inspect;
mod native;
use super::*;
pub(super) const VISIBLE: u32 = (1 << 25) | (1 << 30);
const ENABLED: u32 = 1 << 8;
const ACTIVE: u32 = 1 << 1;

#[derive(PartialEq, Clone)]
pub struct Control {
    object: Object,
    window: Object,
    parent: Option<Object>,
    source: Option<options::OptionSource>,
    web: bool,
    pub truncated: bool,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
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
        11 => "combo box",
        83 => "heading",
        88 => "link",
        29 | 116 => "label",
        32 => "list item",
        51 => "slider",
        52 => "spin button",
        56 => "table cell",
        90 => "table row",
        91 => "tree item",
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
fn semantic_role(r: u32, state: u32) -> Option<&'static str> {
    if matches!(r, 61 | 79) && state & (1 << 7) == 0 {
        return Some("text");
    }
    kind(r)
}
mod frame;
impl Desktop {
    pub fn controls(&self, pid: u32) -> Result<Vec<Control>> {
        self.controls_on(pid, false)
    }
    pub fn controls_on(&self, pid: u32, dialog: bool) -> Result<Vec<Control>> {
        self.scan_controls(pid, dialog, false)
    }
    pub fn web_controls(&self, pid: u32, dialog: bool) -> Result<Vec<Control>> {
        self.scan_controls(pid, dialog, true)
    }
    fn scan_controls(&self, pid: u32, dialog: bool, web: bool) -> Result<Vec<Control>> {
        let window = self.active_frame(pid, web)?;
        // AT-SPI alert, dialog and file chooser must agree with the native surface.
        if matches!(role(&self.interface(&window, API)?)?, 2 | 16 | 19) != dialog {
            return Err("surface_changed");
        }
        let mut todo = VecDeque::from([(window.clone(), None, false)]);
        let mut found: Vec<Control> = Vec::new();
        let mut truncated = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        // Web documents may be larger than a native dialog. Preserve
        // results within a fixed budget and disclose partial searches.
        let limit = if web { 1024 } else { 512 };
        for _ in 0..limit {
            if std::time::Instant::now() > deadline {
                break;
            }
            let Some((node, parent, inside)) = todo.pop_front() else {
                break;
            };
            if node.0 != window.0 {
                return Err("different_app");
            }
            let element = self.interface(&node, API)?;
            let r = role(&element)?;
            if matches!(r, 40 | 82 | 92..=94 | 96) || (r == 95 && !web) {
                continue;
            }
            let state = flags(&element)?;
            if state & VISIBLE != VISIBLE {
                continue;
            }
            let inside = inside || r == 95;
            if inside == web
                && let Some(role) = semantic_role(r, state)
            {
                let name = self.control_name(&node, role)?;
                if (matches!(
                    role,
                    "entry"
                        | "text"
                        | "table row"
                        | "table cell"
                        | "slider"
                        | "spin button"
                        | "combo box"
                        | "tree item"
                        | "list item"
                ) || !name.is_empty())
                    && name.len() <= 100
                    && !name.chars().any(char::is_control)
                {
                    found.push(Control {
                        object: node.clone(),
                        window: window.clone(),
                        parent,
                        source: None,
                        web,
                        truncated: false,
                        selected: (state & (1 << 22) != 0).then_some(state & (1 << 23) != 0),
                        expanded: (state & (1 << 9) != 0).then_some(state & (1 << 10) != 0),
                        role,
                        name,
                        enabled: state & ENABLED != 0,
                        checked: state & (1 << 4) != 0,
                        focused: state & (1 << 12) != 0,
                    });
                }
            }
            if !matches!(r, 61 | 79) {
                let nodes = if web || matches!(r, 31 | 55 | 65 | 66 | 98) {
                    let (nodes, more) = bounded(self, &node, 64)?;
                    truncated |= more;
                    nodes
                } else {
                    children(&element)?
                };
                todo.extend(
                    nodes
                        .into_iter()
                        .map(|child| (child, Some(node.clone()), inside)),
                );
            }
        }
        if !todo.is_empty() {
            if !web || found.is_empty() {
                return Err("traversal_limit");
            }
            truncated = true;
        }
        if self.active_frame(pid, web)? != window {
            return Err("window_changed");
        }
        if truncated {
            for c in &mut found {
                c.truncated = true;
            }
        }
        Ok(found)
    }
}

impl Control {
    fn item(&self) -> bool {
        matches!(
            self.role,
            "list item" | "table cell" | "table row" | "tree item" | "icon"
        )
    }
    fn numeric(&self) -> bool {
        matches!(self.role, "slider" | "spin button")
    }
    pub fn same_control(&self, other: &Self) -> bool {
        self.object == other.object
            && self.parent == other.parent
            && self.window == other.window
            && self.role == other.role
            && self.name == other.name
    }
}
impl Desktop {
    fn confirmed(&self, pid: u32, control: &Control) -> Result<()> {
        if !control.enabled
            || self.active_frame(pid, control.web)? != control.window
            || self.pid(&control.object.0)? != pid
        {
            return Err("control_changed");
        }
        let element = self.interface(&control.object, API)?;
        let state = flags(&element)?;
        if state & (VISIBLE | ENABLED) != VISIBLE | ENABLED
            || (state & (1 << 4) != 0) != control.checked
            || semantic_role(role(&element)?, state) != Some(control.role)
            || control
                .expanded
                .is_some_and(|v| state & (1 << 9) == 0 || v != (state & (1 << 10) != 0))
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
}
#[cfg(test)]
mod tests;
