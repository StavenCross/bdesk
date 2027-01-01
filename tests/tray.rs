//! A private bus and disposable watcher. Never register a test on the desktop bus.
mod support;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc::{Sender, channel},
    time::Duration,
};
use zbus::blocking::{Proxy, connection::Builder};
struct Watcher(Sender<String>);
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str) {
        self.0.send(service.to_owned()).unwrap();
    }
}
struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[test]
fn tray_registers_without_starting_services_and_recovers_after_watcher_restart() {
    let root = tempfile::tempdir().unwrap();
    let mut bus = Guard(
        Command::new("/usr/bin/dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let address = BufReader::new(bus.0.stdout.take().unwrap())
        .lines()
        .next()
        .unwrap()
        .unwrap();
    let conn = || Builder::address(address.as_str()).unwrap();
    let inspect = conn().build().unwrap();
    let _tray = Guard(
        Command::new(support::BIN)
            .arg("tray")
            .env_clear()
            .env("DBUS_SESSION_BUS_ADDRESS", &address)
            .env("XDG_RUNTIME_DIR", root.path())
            .env("XDG_CONFIG_HOME", root.path())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    for generation in 0..2 {
        let (tx, rx) = channel();
        let watcher = conn()
            .serve_at("/StatusNotifierWatcher", Watcher(tx))
            .unwrap()
            .name("org.kde.StatusNotifierWatcher")
            .unwrap()
            .build()
            .unwrap();
        let name = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let proxy = Proxy::new(
            &inspect,
            name.as_str(),
            "/StatusNotifierItem",
            "org.kde.StatusNotifierItem",
        )
        .unwrap();
        assert_eq!(proxy.get_property::<String>("IconName").unwrap(), "bdesk");
        assert_eq!(proxy.get_property::<String>("Status").unwrap(), "Active");
        assert_eq!(
            proxy.get_property::<String>("Title").unwrap(),
            bdesk::package::LABEL
        );
        assert_eq!(
            proxy
                .get_property::<zbus::zvariant::OwnedObjectPath>("Menu")
                .unwrap()
                .as_str(),
            "/Menu"
        );
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
        if generation == 1 {
            let menu =
                Proxy::new(&inspect, name.as_str(), "/Menu", "com.canonical.dbusmenu").unwrap();
            let layout = menu
                .call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
                .unwrap();
            assert_eq!(layout.body().signature().to_string(), "(u(ia{sv}av))");
            let file = root.path().join("autostart/bdesk-tray.desktop");
            for expected in [true, false] {
                menu.call::<_, _, ()>(
                    "Event",
                    &(7i32, "clicked", zbus::zvariant::Value::from(0i32), 0u32),
                )
                .unwrap();
                assert_eq!(file.exists(), expected);
            }
            proxy.call::<_, _, ()>("Activate", &(0i32, 0i32)).unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while !root.path().join(bdesk::package::PRIVATE).exists() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        watcher
            .release_name("org.kde.StatusNotifierWatcher")
            .unwrap();
    }
}
#[test]
fn login_launcher_starts_only_the_tray() {
    let entry = std::fs::read_to_string("packaging/bdesk-tray.desktop").unwrap();
    assert!(entry.lines().any(|line| line == "Exec=bdesk tray"));
    assert!(entry.lines().any(|line| line == "Icon=bdesk"));
}
