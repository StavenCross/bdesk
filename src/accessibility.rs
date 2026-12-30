//! Limit traversal to a single application connection on the selected accessibility bus.
mod controls;
pub use controls::Control;
mod append;
pub use append::TextToolkit;
mod discovery;
mod registry;
mod selection;
use discovery::discover;
pub use registry::Application;
use std::{collections::VecDeque, time::Duration};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    zvariant::OwnedObjectPath,
};

type Object = (String, OwnedObjectPath);
type Result<T> = std::result::Result<T, &'static str>;
const API: &str = "org.a11y.atspi.Accessible";
const EXPIRED: &str = "accessibility_object_lost";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const TEXT: &str = "org.a11y.atspi.Text";
pub struct Desktop {
    bus: Connection,
}
pub struct Editor<'a> {
    desktop: &'a Desktop,
    pid: u32,
    object: Object,
    application: Application,
    recovered: bool,
}
impl Desktop {
    fn character_count(&self, node: &Object) -> Result<i32> {
        let count: zbus::zvariant::OwnedValue = self
            .interface(node, "org.freedesktop.DBus.Properties")?
            .call("Get", &(TEXT, "CharacterCount"))
            .map_err(|_| "count_get")?;
        i32::try_from(count).map_err(|_| "count_type")
    }

    pub fn connect() -> Result<Self> {
        Self::on_session(Builder::session().map_err(|_| "session")?)
    }
    pub fn on_address(addr: &str) -> Result<Self> {
        Self::on_session(Builder::address(addr).map_err(|_| "session")?)
    }
    fn on_session(builder: Builder<'_>) -> Result<Self> {
        let timeout = Duration::from_secs(2);
        let session = builder
            .method_timeout(timeout)
            .build()
            .map_err(|_| "session")?;
        let proxy = Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")
            .map_err(|_| "a11y_bus")?;
        let address: String = proxy.call("GetAddress", &()).map_err(|_| "a11y_address")?;
        Ok(Self {
            bus: Builder::address(address.as_str())
                .map_err(|_| "address")?
                .method_timeout(timeout)
                .build()
                .map_err(|_| "accessibility_bus")?,
        })
    }
    fn interface<'a>(&'a self, object: &'a Object, api: &'static str) -> Result<Proxy<'a>> {
        Proxy::new(&self.bus, object.0.as_str(), object.1.as_str(), api).map_err(|_| EXPIRED)
    }
    pub fn editable(&self, pid: u32) -> Result<Editor<'_>> {
        self.bound_editor(pid, None)
    }
    pub fn bound_editor(&self, pid: u32, recovered: Option<&Application>) -> Result<Editor<'_>> {
        discover(|| self.find_editor(pid, recovered))
    }
    fn find_editor(&self, pid: u32, recovered: Option<&Application>) -> Result<Editor<'_>> {
        let app = self.application(pid, recovered)?;
        let owner = app.0.clone();
        let mut queue = VecDeque::from([app.clone()]);
        let mut candidate = None;
        for _ in 0..512 {
            let Some(object) = queue.pop_front() else {
                return candidate.ok_or("no_editable");
            };
            if object.0 != owner {
                return Err("different_app");
            }
            let p = self.interface(&object, API)?;
            // Skip menus and toolbars rather than walking every available command.
            let role: u32 = p.call("GetRole", &()).map_err(|_| "role")?;
            if matches!(role, 33..=35 | 40 | 41 | 63) {
                continue;
            }
            // Qt can retain defunct children under a hidden panel after a
            // picker closes. Only traverse visible branches of the application.
            let states: Vec<u32> = p.call("GetState", &()).map_err(|_| EXPIRED)?;
            let state = *states.first().ok_or(EXPIRED)?;
            if object != app && state & controls::VISIBLE != controls::VISIBLE {
                continue;
            }
            if ready(state) {
                let interfaces: Vec<String> =
                    p.call("GetInterfaces", &()).map_err(|_| "interfaces")?;
                if interfaces.iter().any(|v| v == EDITABLE) {
                    if candidate.is_some() {
                        return Err("ambiguous_editor");
                    }
                    candidate = Some(Editor {
                        desktop: self,
                        pid,
                        object: object.clone(),
                        application: Application(app.clone()),
                        recovered: recovered.is_some(),
                    });
                }
            }
            let children: Vec<Object> = p.call("GetChildren", &()).map_err(|_| "children")?;
            queue.extend(children);
        }
        Err("traversal_limit")
    }
}
impl Editor<'_> {
    pub fn application(&self) -> Application {
        self.application.clone()
    }
    pub fn identity(&self) -> (String, String) {
        (self.object.0.clone(), self.object.1.to_string())
    }
    fn character_count(&self) -> Result<i32> {
        self.desktop.character_count(&self.object)
    }
    pub fn text(&self) -> Result<String> {
        // A human can paste more than the note limit. Request only a bounded
        // range, including room for a newline KWrite may add on save.
        const LIMIT: usize = 65_537;
        let count = self.character_count()?;
        let units = usize::try_from(count).map_err(|_| "count_type")?;
        if units > LIMIT {
            return Err("editor_too_large");
        }
        let text: String = self
            .desktop
            .interface(&self.object, TEXT)?
            .call("GetText", &(0i32, count))
            .map_err(|_| "read")?;
        if text.len() > LIMIT {
            return Err("editor_too_large");
        }
        // Do not accept a prefix as the whole document if it grew mid-read.
        if self.character_count()? != count
            || (text.chars().count() != units && text.encode_utf16().count() != units)
        {
            return Err("character_count_changed");
        }
        Ok(text)
    }
    pub fn bounds(&self) -> Result<(i32, i32, i32, i32)> {
        self.verify_focus()?;
        self.desktop
            .interface(&self.object, "org.a11y.atspi.Component")?
            .call("GetExtents", &(0u32,))
            .map_err(|_| "no_editor_geometry")
    }
    fn verify_focus(&self) -> Result<()> {
        let state: Vec<u32> = self
            .desktop
            .interface(&self.object, API)?
            .call("GetState", &())
            .map_err(|_| EXPIRED)?;
        if self.desktop.pid(&self.object.0)? != self.pid
            || !state.first().is_some_and(|s| ready(*s))
        {
            return Err("target_changed");
        }
        Ok(())
    }
    fn find_button(&self, label: &str) -> Result<Object> {
        let app = self
            .desktop
            .application(self.pid, self.recovered.then_some(&self.application))?;
        let mut queue = VecDeque::from([app]);
        let mut found = None;
        let mut count = 0;
        while let Some(node) = queue.pop_front() {
            if node.0 != self.object.0 {
                return Err("different_app");
            }
            count += 1;
            if count > 512 {
                return Err("traversal_limit");
            }
            let proxy = self.desktop.interface(&node, API)?;
            let role: u32 = proxy.call("GetRole", &()).map_err(|_| "role")?;
            if matches!(role, 33..=35 | 40 | 41) {
                continue;
            }
            if role == 43 && self.desktop.name(&node)? == label {
                let state: Vec<u32> = proxy.call("GetState", &()).map_err(|_| EXPIRED)?;
                let required = (1 << 8) | (1 << 25) | (1 << 30);
                if state.first().is_some_and(|s| s & required == required)
                    && found.replace(node.clone()).is_some()
                {
                    return Err("ambiguous_action");
                }
            }
            let children: Vec<Object> = proxy.call("GetChildren", &()).map_err(|_| "children")?;
            queue.extend(children);
        }
        found.ok_or("missing_button")
    }
    // Only for a known single-document application in a disposable session.
    pub fn activate(&self, label: &str) -> Result<()> {
        self.activate_checked(label, || Ok(()))
    }
    pub fn activate_checked(&self, label: &str, before: impl FnOnce() -> Result<()>) -> Result<()> {
        let button = discover(|| self.find_button(label))?;
        self.desktop.press_object(&button, || {
            self.verify_focus()?;
            before()
        })
    }
    pub fn replace(&self, value: &str) -> Result<()> {
        self.replace_checked(value, || Ok(()))
    }
    pub fn replace_checked(&self, value: &str, before: impl FnOnce() -> Result<()>) -> Result<()> {
        if self.desktop.pid(&self.object.0)? != self.pid {
            return Err("target_changed");
        }
        self.verify_focus()?;
        before()?;
        let done: bool = self
            .desktop
            .interface(&self.object, EDITABLE)?
            .call("SetTextContents", &(value,))
            .map_err(|_| "unknown")?;
        if !done {
            return Err("declined");
        }
        Ok(())
    }
}

fn press_index(actions: &[(String, String, String)]) -> Result<usize> {
    let mut presses = actions.iter().enumerate().filter(|(_, a)| {
        matches!(
            a.0.as_str(),
            "Press" | "press" | "click" | "Click" | "check" | "uncheck"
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

// AT-SPI state bits: editable, enabled, focused, showing and visible.
fn ready(flags: u32) -> bool {
    const REQUIRED: u32 = (1 << 7) | (1 << 8) | (1 << 12) | (1 << 25) | (1 << 30);
    flags & REQUIRED == REQUIRED
}

#[test]
fn hidden_or_unfocused_editor_is_not_a_target() {
    assert!(!ready(0x1020980));
    assert!(ready(0x43021980));
    assert!(!ready(0x43021980 & !(1 << 12)));
}

impl Editor<'_> {
    // Do not guess which Qt top-level corresponds to the focused X window.
    pub fn frame_bounds(&self) -> Result<(i32, i32, i32, i32)> {
        self.verify_focus()?;
        let app = &self.application.0;
        let frames: Vec<Object> = self
            .desktop
            .interface(app, API)?
            .call("GetChildren", &())
            .map_err(|_| EXPIRED)?;
        let [frame] = frames.as_slice() else {
            return Err(EXPIRED);
        };
        if frame.0 != app.0 {
            return Err(EXPIRED);
        }
        self.desktop
            .interface(frame, "org.a11y.atspi.Component")?
            .call("GetExtents", &(0u32,))
            .map_err(|_| EXPIRED)
    }
}
