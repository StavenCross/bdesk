//! A passive KDE launcher. Only deliberate activation starts the viewer.
//! Watch the tray host so starting early at login and panel restarts both work.
use std::{
    process::{Command, Stdio},
    time::Duration,
};
use zbus::blocking::{Proxy, connection::Builder, fdo::DBusProxy};

mod menu;
const HOST: &str = "org.kde.StatusNotifierWatcher";
const SERVICE: &str = "org.bdesk.ViewerTray";
struct Item;

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "bdesk"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        bdesk::package::LABEL
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "bdesk"
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> zbus::zvariant::ObjectPath<'static> {
        zbus::zvariant::ObjectPath::from_static_str("/Menu").unwrap()
    }

    fn activate(&self, _x: i32, _y: i32) -> zbus::fdo::Result<()> {
        launch("toggle")
    }
}
fn launch(mode: &str) -> zbus::fdo::Result<()> {
    let failed = |_| zbus::fdo::Error::Failed("Viewer unavailable".into());
    // Quitting the login tray must not terminate a viewer in its service group.
    let exe = std::env::current_exe().map_err(failed)?;
    let mut command = if bdesk::package::REVISION.is_some()
        && std::env::var_os("XDG_RUNTIME_DIR").as_deref()
            == Some(std::ffi::OsStr::new(&format!(
                "/run/user/{}",
                rustix::process::getuid().as_raw()
            ))) {
        let mut c = Command::new("/usr/bin/systemd-run");
        c.args([
            "--user",
            "--quiet",
            "--collect",
            "--property=PartOf=graphical-session.target",
        ])
        .arg(exe);
        c
    } else {
        Command::new(exe)
    };
    command.arg("view");
    if mode != "full" {
        command.arg(mode);
    }
    let mut viewer = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    std::thread::spawn(move || {
        let _ = viewer.wait();
    });
    Ok(())
}

fn run() -> zbus::Result<()> {
    let connection = Builder::session()?
        .method_timeout(Duration::from_secs(3))
        .serve_at("/StatusNotifierItem", Item)?
        .serve_at("/Menu", menu::Menu)?
        .name(SERVICE)?
        .build()?;
    let bus = DBusProxy::new(&connection)?;
    let changes = bus.receive_name_owner_changed_with_args(&[(0, HOST)])?;
    let register = || -> zbus::Result<()> {
        let host = Proxy::new(&connection, HOST, "/StatusNotifierWatcher", HOST)?;
        host.call("RegisterStatusNotifierItem", &(SERVICE,))
    };
    if bus.name_has_owner(HOST.try_into()?)? {
        register()?;
    }
    for change in changes {
        if change.args()?.new_owner().is_some() {
            register()?;
        }
    }
    Ok(())
}
pub fn serve() -> crate::Result<serde_json::Value> {
    run().map_err(|_| ("unavailable", "tray_unavailable"))?;
    Ok(serde_json::json!({}))
}
