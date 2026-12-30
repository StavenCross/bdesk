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
const SENSITIVE: u32 = 1 << 24;
const ACTIVE: u32 = 1 << 1;

#[derive(PartialEq, Clone)]
pub struct Control {
    object: Object,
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
        62 | 130 => "toggle",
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
mod scan;
pub use scan::ControlPage;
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
    fn toolkit_field(&self, app: &Object, key: &str) -> Result<String> {
        let value: zbus::zvariant::OwnedValue = self
            .interface(app, "org.freedesktop.DBus.Properties")?
            .call("Get", &("org.a11y.atspi.Application", key))
            .map_err(|_| "toolkit_unknown")?;
        String::try_from(value).map_err(|_| "toolkit_unknown")
    }

    // GTK4 publishes SENSITIVE instead of ENABLED, including on Libadwaita widgets.
    // Bind the flag to the discovered peer and re-read its value before dispatch.
    fn enabled_flag(&self, app: &Object) -> u32 {
        if self
            .toolkit_field(app, "ToolkitName")
            .is_ok_and(|name| name.eq_ignore_ascii_case("gtk"))
            && self
                .toolkit_field(app, "Version")
                .is_ok_and(|v| v.starts_with("4."))
        {
            return SENSITIVE;
        }
        ENABLED
    }

    fn confirmed(&self, pid: u32, control: &Control) -> Result<()> {
        if !control.enabled
            || self.active_frame(pid, control.web)? != control.window
            || self.pid(&control.object.0)? != pid
        {
            return Err("control_changed");
        }
        let element = self.interface(&control.object, API)?;
        let state = flags(&element)?;
        if state & VISIBLE != VISIBLE
            || state & control.enabled_flag == 0
            || (state & (1 << 4) != 0) != control.checked
            || semantic_role(role(&element)?, state) != Some(control.role)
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
