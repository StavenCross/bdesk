//! Bounded semantic discovery for the selected process only. Ordinary scans skip documents,
//! password fields and hidden branches. Never cache entry contents.
mod collection;
mod entry;
mod options;
use collection::bounded;
mod generic;
mod inspect;
mod native;
use super::*;
pub(super) const VISIBLE: u32 = (1 << 25) | (1 << 30);
const ENABLED: u32 = 1 << 8;
const SENSITIVE: u32 = 1 << 24;
const ACTIVE: u32 = 1 << 1;

#[derive(PartialEq, Clone)]
pub struct Control {
    object: Object,
    native_id: u32,
    pub map_parent: Option<u32>,
    pub branch: Option<Vec<i32>>,
    pub native_role: Option<String>,
    pub path_only: bool,
    inspected: Option<generic::Inspected>,
    bridge: Option<Box<[Object; 3]>>,
    window: Object,
    parent: Option<Object>,
    source: Option<options::OptionSource>,
    web: bool,
    pub truncated: bool,
    pub child_start: i32,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub role: &'static str,
    pub name: String,
    enabled_flag: u32,
    pub enabled: bool,
    pub checked: bool,
    pub mixed: bool,
    pub focused: bool,
}
fn flags(element: &Proxy<'_>) -> Result<u32> {
    Ok(observed_flags(element)?.0)
}
fn observed_flags(element: &Proxy<'_>) -> Result<(u32, bool)> {
    let states: Vec<u32> = element.call("GetState", &()).map_err(|_| EXPIRED)?;
    Ok((
        *states.first().ok_or(EXPIRED)?,
        states.get(1).is_some_and(|v| v & 1 != 0),
    ))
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
        71 | 83 => "heading",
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
        62 | 130 => "toggle",
        61 | 79 => "entry",
        _ => return None,
    })
}
// GTK4 toggle buttons report PRESSED. Switches use CHECKED.
fn checked(role: u32, state: u32, enabled_flag: u32) -> bool {
    let bit = if enabled_flag == SENSITIVE && role == 62 {
        20
    } else {
        4
    };
    state & (1 << bit) != 0
}

fn semantic_role(r: u32, state: u32) -> Option<&'static str> {
    if matches!(r, 61 | 79) && state & (1 << 7) == 0 {
        return Some("text");
    }
    kind(r)
}
mod frame;
mod scan;
pub use scan::ControlPage;
impl Control {
    pub fn siblings(&self, other: &Control) -> bool {
        self.parent.is_some() && self.parent == other.parent
    }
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
            && self.native_id == other.native_id
            && self.path_only == other.path_only
            && self.branch == other.branch
            && self.parent == other.parent
            && self.bridge == other.bridge
            && self.window == other.window
            && self.role == other.role
            && self.name == other.name
    }
}
impl Desktop {
    fn toolkit_field(&self, app: &Object, key: &str) -> Result<String> {
        let value: zbus::zvariant::OwnedValue = self
            .interface(app, "org.freedesktop.DBus.Properties")?
            .call("Get", &("org.a11y.atspi.Application", key))
            .map_err(|_| "toolkit_unknown")?;
        String::try_from(value).map_err(|_| "toolkit_unknown")
    }

    // GTK4 publishes SENSITIVE instead of ENABLED, including on Libadwaita widgets.
    // Bind the flag to the discovered peer and re-read its value before dispatch.
    fn enabled_flag(&self, app: &Object, toolkit: &str) -> u32 {
        if toolkit.eq_ignore_ascii_case("gtk")
            && self
                .toolkit_field(app, "Version")
                .is_ok_and(|v| v.starts_with("4."))
        {
            return SENSITIVE;
        }
        ENABLED
    }

    // A child can still report SENSITIVE when its containing panel is disabled.
    // Recheck the live path to the same frame, including after a reparent.
    fn sensitive_path(&self, node: &Object, window: &Object) -> Result<bool> {
        let mut current = node.clone();
        for _ in 0..64 {
            if &current == window {
                return Ok(true);
            }
            let parent: zbus::zvariant::OwnedValue = self
                .interface(&current, "org.freedesktop.DBus.Properties")?
                .call("Get", &(API, "Parent"))
                .map_err(|_| EXPIRED)?;
            current = Object::try_from(parent).map_err(|_| EXPIRED)?;
            if current.0 != window.0 || flags(&self.interface(&current, API)?)? & SENSITIVE == 0 {
                return Ok(false);
            }
        }
        Err("traversal_limit")
    }

    fn confirmed(&self, pid: u32, control: &Control) -> Result<()> {
        if !control.enabled
            || self.active_frame(pid, control.web)? != control.window
            || self.pid(&control.object.0)? != pid
        {
            return Err("control_changed");
        }
        // A Flutter leaf can survive detachment. Require a fresh path from
        // the same active frame through the original visible host and panel.
        if (control.bridge.is_some() || control.branch.is_some())
            && !self
                .rescan(
                    pid,
                    matches!(role(&self.interface(&control.window, API)?)?, 2 | 16 | 19),
                    control,
                )?
                .controls
                .iter()
                .any(|live| live.enabled && live.same_control(control))
        {
            return Err("control_changed");
        }
        let element = self.interface(&control.object, API)?;
        let (state, mixed) = observed_flags(&element)?;
        let r = role(&element)?;
        if state & VISIBLE != VISIBLE
            || state & control.enabled_flag == 0
            || (control.enabled_flag == SENSITIVE
                && !self.sensitive_path(&control.object, &control.window)?)
            || checked(r, state, control.enabled_flag) != control.checked
            || mixed != control.mixed
            || r != control.native_id
            || semantic_role(r, state).unwrap_or("unknown") != control.role
            || control
                .expanded
                .is_some_and(|v| state & (1 << 9) == 0 || v != (state & (1 << 10) != 0))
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
        self.press_object(&control.object, control.role, || {
            self.confirmed(pid, control)?;
            before()
        })
    }
}
#[cfg(test)]
mod tests;

fn ordinary_name(role: &str, web: bool, name: &str) -> bool {
    let anonymous = matches!(
        role,
        "entry"
            | "button"
            | "checkbox"
            | "toggle"
            | "radio"
            | "text"
            | "table row"
            | "table cell"
            | "slider"
            | "spin button"
            | "combo box"
            | "tree item"
            | "list item"
    );
    (anonymous || !name.is_empty())
        && (name.len() <= 100 || (web && role == "label" && name.chars().count() <= 1024))
        && !name.chars().any(char::is_control)
}

// Propagate only known structural parents. Lists, documents, custom containers,
// text, embedded providers and sensitive descendants cannot reopen this path.
fn map_container(role: u32, document: bool) -> Option<u32> {
    (!document
        && matches!(
            role,
            16 | 20 | 22 | 23 | 30 | 33 | 34 | 35 | 38 | 39 | 41 | 53 | 63 | 69
        ))
    .then_some(role)
}
