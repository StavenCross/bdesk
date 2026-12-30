//! Keep only a verified application root. Rediscover controls on every request.
use super::*;
#[derive(Clone)]
pub struct Application(pub(super) Object);
impl Desktop {
    pub(super) fn pid(&self, name: &str) -> Result<u32> {
        if !name.starts_with(':') {
            return Err(EXPIRED);
        }
        self.bus_pid(name)
    }
    fn bus_pid(&self, name: &str) -> Result<u32> {
        let dbus = Proxy::new(
            &self.bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .map_err(|_| EXPIRED)?;
        dbus.call("GetConnectionUnixProcessID", &(name,))
            .map_err(|_| EXPIRED)
    }
    // GTK icon views can expose the caption only through AT-SPI Text.
    pub(super) fn control_name(&self, node: &Object, role: &str) -> Result<String> {
        let name = self.name(node)?;
        if role == "list item" && name.is_empty() {
            return self.row_name(node);
        }
        if role == "icon" && name.is_empty() {
            return Ok(self
                .interface(node, TEXT)?
                .call("GetText", &(0i32, 101i32))
                .unwrap_or_default());
        }
        Ok(name)
    }
    pub(super) fn name(&self, node: &Object) -> Result<String> {
        let name: zbus::zvariant::OwnedValue = self
            .interface(node, "org.freedesktop.DBus.Properties")?
            .call("Get", &(API, "Name"))
            .map_err(|_| "name_get")?;
        String::try_from(name).map_err(|_| "name_type")
    }
    // Check the private child without activating a replacement through D-Bus.
    pub fn registry_owned_by(&self, pid: u32) -> bool {
        self.bus_pid("org.a11y.atspi.Registry") == Ok(pid)
    }
    pub fn check_registry(&self) -> Result<()> {
        self.applications().map(drop)
    }
    fn applications(&self) -> Result<Vec<Object>> {
        let registry = Proxy::new(
            &self.bus,
            "org.a11y.atspi.Registry",
            "/org/a11y/atspi/accessible/root",
            API,
        )
        .map_err(|_| "registry")?;
        registry
            .call("GetChildren", &())
            .map_err(|_| "application_list")
    }
    pub(super) fn application(&self, pid: u32, recovered: Option<&Application>) -> Result<Object> {
        let mut apps = self
            .applications()?
            .into_iter()
            .filter(|a| self.pid(&a.0) == Ok(pid));
        // A replacement registry can omit an existing Qt window. Only
        // follow its original unique peer on the surviving bus, with a
        // fresh PID check. A conflicting entry always blocks recovery.
        let app = match (apps.next(), recovered) {
            (None, Some(Application(root))) if self.pid(&root.0)? == pid => root.clone(),
            (None, _) => return Err("no_app"),
            (Some(app), Some(Application(root))) if app != *root => return Err("different_app"),
            (Some(app), _) => app,
        };
        if apps.next().is_some() {
            return Err("ambiguous_app");
        }
        Ok(app)
    }
}
