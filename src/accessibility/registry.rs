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
                .call("GetText", &(0i32, ICON_CAPTION_END))
                .unwrap_or_default());
        }
        Ok(name)
    }
    pub(super) fn name(&self, node: &Object) -> Result<String> {
        self.accessible_string(node, "Name")
    }
    pub(super) fn accessible_string(&self, node: &Object, key: &str) -> Result<String> {
        let name: zbus::zvariant::OwnedValue = self
            .interface(node, "org.freedesktop.DBus.Properties")?
            .call("Get", &(API, key))
            .map_err(|_| "name_get")?;
        String::try_from(name).map_err(|_| "name_type")
    }
    // Check the private child without activating a replacement through D-Bus.
    pub fn registry_owned_by(&self, pid: u32) -> bool {
        self.bus_pid("org.a11y.atspi.Registry") == Ok(pid)
    }
    // Gecko can wait for an AT-SPI listener before exposing an application.
    // Announce demand once without setting desktop preferences or consuming events.
    pub fn request_provider(&self) -> Result<()> {
        // A lost reply must not leave a listener on the controller connection.
        let transient = Self::open_bus(&self.address)?;
        let registry = Proxy::new(
            &transient,
            "org.a11y.atspi.Registry",
            "/org/a11y/atspi/registry",
            "org.a11y.atspi.Registry",
        )
        .map_err(|_| "registry")?;
        let event = "object:state-changed:focused";
        registry
            .call::<_, _, ()>("RegisterEvent", &(event, Vec::<String>::new(), ""))
            .map_err(|_| "registry")?;
        registry
            .call("DeregisterEvent", &(event, ""))
            .map_err(|_| "registry")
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
        let Some(second) = apps.next() else {
            return Ok(app);
        };
        if recovered.is_some() {
            return Err("ambiguous_app");
        }
        // A single proxy may publish both an empty helper and the UI.
        let roots: Vec<_> = [app, second].into_iter().chain(apps).collect();
        let index = sole_root(roots.iter().map(|node| {
            let count: zbus::zvariant::OwnedValue = self
                .interface(node, "org.freedesktop.DBus.Properties")?
                .call("Get", &(API, "ChildCount"))
                .map_err(|_| EXPIRED)?;
            u32::try_from(i32::try_from(count).map_err(|_| EXPIRED)?).map_err(|_| EXPIRED)
        }))?;
        Ok(roots[index].clone())
    }
}

#[test]
fn flatpak_match_is_instance_specific() {
    let group = "0::/user.slice/app-flatpak-org.example.App-318.scope\n";
    let info = "[Application]\nname=org.example.App\n[Instance]\ninstance-id=318\n";
    assert!(instance_matches(group, info));
    assert!(!instance_matches(&group.replace("318", "1318"), info));
    assert!(!instance_matches(&group.replace("example", "other"), info));
    assert!(!instance_matches("0::/user.slice/app.slice\n", info));
}

// Only the compositor path needs this translation. Keep private processes,
// ordinary AT-SPI peers and recovered editor identities on exact PID matching.
impl Desktop {
    pub fn surface_peer(&self, pid: u32) -> Result<u32> {
        let peers: std::collections::BTreeSet<_> = self
            .applications()?
            .into_iter()
            .filter_map(|a| self.pid(&a.0).ok())
            .collect();
        if peers.contains(&pid) {
            return Ok(pid);
        }
        let group = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).map_err(|_| "no_app")?;
        if !group.contains("/app-flatpak-") {
            return Err("no_app");
        }
        let info = std::fs::read_to_string(format!("/proc/{pid}/root/.flatpak-info"))
            .map_err(|_| "no_app")?;
        if !instance_matches(&group, &info) {
            return Err("no_app");
        }
        let mut matches = peers.into_iter().filter(|peer| {
            std::fs::read_link(format!("/proc/{peer}/exe"))
                .is_ok_and(|p| p == std::path::Path::new("/usr/bin/xdg-dbus-proxy"))
                && std::fs::read_to_string(format!("/proc/{peer}/cgroup")).is_ok_and(|g| g == group)
        });
        let peer = matches.next().ok_or("no_app")?;
        if matches.next().is_some() {
            return Err("ambiguous_app");
        }
        Ok(peer)
    }
}
fn instance(info: &str) -> Option<(&str, &str)> {
    let field = |key: &str| {
        info.lines()
            .find_map(|s| s.strip_prefix(key))
            .filter(|v| !v.is_empty())
    };
    let id = field("instance-id=")?;
    id.bytes()
        .all(|c| c.is_ascii_digit())
        .then_some((field("name=")?, id))
}
fn same_instance(client: &str, proxy: &str) -> bool {
    instance(client).is_some_and(|key| Some(key) == instance(proxy))
}
fn instance_matches(group: &str, info: &str) -> bool {
    let Some((name, id)) = instance(info) else {
        return false;
    };
    group
        .trim_end()
        .ends_with(&format!("/app-flatpak-{name}-{id}.scope"))
}

#[test]
#[ignore = "read-only Flatpak trial with an explicitly supplied visible app PID"]
fn registered_flatpak_peer() {
    let pid = std::env::var("BDESK_TEST_WINDOW_PID")
        .unwrap()
        .parse()
        .unwrap();
    let desktop = Desktop::connect().unwrap();
    let peer = desktop.surface_peer(pid).unwrap();
    assert_ne!(pid, peer);
    let web = std::env::var_os("BDESK_TEST_WEB").is_some();
    let (title, dialog) = desktop.active_surface(peer, web).unwrap();
    assert!(!title.is_empty());
    let rows = if web {
        desktop.web_controls(peer, dialog)
    } else {
        desktop.controls_on(peer, dialog)
    }
    .unwrap();
    assert!(!rows.is_empty());
    assert_eq!(desktop.surface_peer(pid), Ok(peer));
    eprintln!(
        "Visible controls {} buttons {}",
        rows.len(),
        rows.iter().filter(|c| c.role == "button").count()
    );
}

// A private desktop registration starts in a fresh POSIX session. Flatpak
// can give the window and its accessibility proxy different process groups.
pub fn in_session(pid: u32, session: u32) -> bool {
    use rustix::process::{Pid, getsid};
    Pid::from_raw(pid as i32)
        .and_then(|p| getsid(Some(p)).ok())
        .is_some_and(|s| s.as_raw_nonzero().get() as u32 == session)
}

impl Desktop {
    pub fn registered_peer(&self, client: u32, session: u32) -> Result<u32> {
        if !in_session(client, session) {
            return Err("application_unavailable");
        }
        let mut proxy = None;
        for (name, _) in self.applications()? {
            let Ok(peer) = self.pid(&name) else { continue };
            if peer == client {
                return Ok(peer);
            }
            if in_session(peer, session)
                && std::fs::read_link(format!("/proc/{peer}/exe"))
                    .is_ok_and(|p| p == std::path::Path::new("/usr/bin/xdg-dbus-proxy"))
            {
                // A launcher may start unrelated helpers in the same session.
                let info = |pid| {
                    std::fs::read_to_string(format!("/proc/{pid}/root/.flatpak-info"))
                        .unwrap_or_default()
                };
                if !same_instance(&info(client), &info(peer)) {
                    continue;
                }
                if proxy.is_some_and(|other| other != peer) {
                    return Err("ambiguous_app");
                }
                proxy = Some(peer);
            }
        }
        proxy.ok_or("no_app")
    }
}

#[test]
fn sandbox_peer_needs_the_same_instance() {
    let a = "name=org.example.App\ninstance-id=321\n";
    assert!(same_instance(a, a));
    assert!(!same_instance(a, &a.replace("321", "322")));
    assert!(!same_instance(a, &a.replace("App", "Other")));
    assert!(!same_instance("", ""));
}

#[test]
fn helper_roots_cannot_hide_or_steal_a_window() {
    assert_eq!(sole_root([Ok(0), Ok(1)]), Ok(1));
    assert_eq!(sole_root([Ok(2), Ok(0)]), Ok(0));
    assert!(sole_root([Ok(1), Ok(1)]).is_err());
    assert!(sole_root([Ok(0), Ok(0)]).is_err());
    assert!(sole_root([Ok(1), Err("unavailable")]).is_err());
}

fn sole_root(counts: impl IntoIterator<Item = Result<u32>>) -> Result<usize> {
    let mut selected = None;
    for (index, count) in counts.into_iter().enumerate() {
        if count? > 0 && selected.replace(index).is_some() {
            return Err("ambiguous_app");
        }
    }
    selected.ok_or("no_app")
}
