//! Disposable compositor test only. Never exercise a caller's session.
use std::{
    env, fs,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use zbus::blocking::{Connection, Proxy};

#[test]
#[ignore = "use an isolated user unit and bound its lifetime"]
fn isolated_kwin() {
    lab("single")
}
#[test]
#[ignore = "disposable two-output virtual KWin"]
fn isolated_monitors() {
    lab("dual")
}
#[path = "kwin/lifetime.rs"]
mod lifetime;
#[path = "kwin/output.rs"]
mod output;
mod support;
#[test]
#[ignore = "personal checkout on disposable virtual KWin output"]
fn isolated_output_change() {
    lab("output")
}
fn lab(case: &str) {
    let root = tempfile::Builder::new()
        .prefix("bdesk-lab-")
        .tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap())
        .unwrap();
    let status = Command::new("/usr/bin/dbus-run-session")
        .args(["--"])
        .arg(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "guest", "--nocapture"])
        .env_clear()
        .current_dir(root.path())
        .env("HOME", root.path())
        .env("XDG_RUNTIME_DIR", root.path())
        .env("XDG_CURRENT_DESKTOP", "KDE")
        .env("KDE_SESSION_VERSION", "6")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
        .env("XDG_SESSION_TYPE", "wayland")
        .env("WAYLAND_DISPLAY", "wayland-bdesk-lab")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .env("LANG", "C.UTF-8")
        .env("PATH", "/usr/bin:/bin")
        .env("BDESK_DISPOSABLE", "1")
        .env("OUTPUT_COUNT", if case != "single" { "2" } else { "1" })
        .env("BDESK_LAB_CASE", case)
        .status()
        .unwrap();
    assert!(status.success())
}
fn child(exe: &str, args: &[&str]) -> Child {
    Command::new(exe)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}
fn pid(bus: &Connection, name: &str) -> Option<u32> {
    Proxy::new(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .unwrap()
    .call("GetConnectionUnixProcessID", &(name,))
    .ok()
}
fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "readiness timeout"
        );
        thread::sleep(Duration::from_millis(60))
    }
}
#[test]
#[ignore = "private subprocess of isolated_kwin"]
fn guest() {
    if env::var("BDESK_DISPOSABLE").as_deref() != Ok("1") {
        panic!("isolated guest required");
    }
    let dir = env::current_dir().unwrap();
    assert_eq!(env::var_os("HOME").unwrap(), dir);
    assert_eq!(env::var_os("XDG_RUNTIME_DIR").unwrap(), dir);
    assert!(
        dir.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("bdesk-lab-")
    );
    assert_eq!(env::var("WAYLAND_DISPLAY").unwrap(), "wayland-bdesk-lab");
    assert!(!dir.join("wayland-bdesk-lab").exists());
    let bus = Connection::session().unwrap();
    assert_eq!(pid(&bus, "org.kde.KWin"), None);
    if env::var("BDESK_LAB_CASE").as_deref() == Ok("dual") {
        remote::wallet();
    }
    let kwin = child(
        "/usr/bin/kwin_wayland",
        &[
            "--virtual",
            "--output-count",
            &env::var("OUTPUT_COUNT").unwrap(),
            "--width",
            "1280",
            "--height",
            "900",
            "--socket",
            "wayland-bdesk-lab",
            "--no-kactivities",
            "--no-lockscreen",
            "--no-global-shortcuts",
        ],
    );
    assert_eq!(wait(|| pid(&bus, "org.kde.KWin")), kwin.id());
    let a11y = child(
        "/usr/libexec/at-spi-bus-launcher",
        &["--launch-immediately"],
    );
    assert_eq!(wait(|| pid(&bus, "org.a11y.Bus")), a11y.id());
    let registry = child("/usr/libexec/at-spi2-registryd", &[]);
    if env::var("BDESK_LAB_CASE").as_deref() == Ok("lifetime") {
        lifetime::exercise(&bus);
        return stop([("registry", registry), ("bus", a11y), ("compositor", kwin)]);
    }
    if env::var("BDESK_LAB_CASE").as_deref() == Ok("output") {
        output::exercise(&bus, kwin.id());
        return stop([("registry", registry), ("bus", a11y), ("compositor", kwin)]);
    }
    let pipe = child("/usr/bin/pipewire", &[]);
    wait(|| dir.join("pipewire-0").exists().then_some(()));
    let policy = child("/usr/bin/wireplumber", &["-p", "policy"]);
    wait(|| {
        Command::new("/usr/bin/pw-cli")
            .args(["list-objects", "Client"])
            .output()
            .ok()
            .filter(|v| {
                v.status.success() && String::from_utf8_lossy(&v.stdout).contains("WirePlumber")
            })
    });
    let portal = Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.RemoteDesktop",
    )
    .unwrap();
    assert!(portal.get_property::<u32>("AvailableDeviceTypes").unwrap() & 1 != 0);
    let kde = pid(&bus, "org.freedesktop.impl.portal.desktop.kde").unwrap();
    assert_eq!(
        fs::read_link(format!("/proc/{kde}/exe")).unwrap(),
        std::path::Path::new("/usr/libexec/xdg-desktop-portal-kde")
    );
    fs::write("editor.txt", b"").unwrap();
    let editor = child("/usr/bin/kwrite", &["editor.txt"]);
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    wait(|| desktop.editable(editor.id()).ok());
    let result = if env::var("OUTPUT_COUNT").unwrap() == "2" {
        remote::displays(kde)
    } else {
        exercise(kwin.id(), kde, &desktop, editor.id())
    };
    assert_eq!(pid(&bus, "org.kde.KWin"), Some(kwin.id()));
    if result.is_ok() {
        let quit = Proxy::new(
            &bus,
            format!("org.kde.kwrite-{}", editor.id()),
            "/kwrite/MainWindow_1/actions/file_quit",
            "org.qtproject.Qt.QAction",
        )
        .unwrap();
        let _: () = quit.call("trigger", &()).unwrap();
        wait(|| {
            pid(&bus, &format!("org.kde.kwrite-{}", editor.id()))
                .is_none()
                .then_some(())
        });
    }
    stop([
        ("editor", editor),
        ("policy", policy),
        ("pipe", pipe),
        ("registry", registry),
        ("bus", a11y),
        ("compositor", kwin),
    ]);
    result.unwrap()
}
#[path = "kwin/cleanup.rs"]
mod cleanup;
use cleanup::stop;
#[path = "kwin/focus.rs"]
mod focus;
#[path = "kwin/remote.rs"]
mod remote;
fn exercise(
    kwin: u32,
    kde: u32,
    desktop: &bdesk::accessibility::Desktop,
    editor: u32,
) -> Result<(), &'static str> {
    let open = |allow| {
        let remote = remote::Keyboard::create()?;
        remote.start(|| {
            thread::sleep(Duration::from_millis(550));
            dialog(kde, allow)
        })?;
        wait(|| desktop.editable(editor).ok());
        Ok(remote)
    };
    assert!(matches!(open(false), Err("cancelled" | "denied")));
    eprintln!("denial verified");
    let remote = open(true)?;
    remote.key(42, true)?;
    remote.key(30, true)?;
    remote.key(30, false)?;
    let read = || desktop.editable(editor).ok()?.text().ok();
    wait(|| (read().as_deref() == Some("A")).then_some(()));
    eprintln!("shifted input confirmed");
    drop(remote);
    thread::sleep(Duration::from_millis(250));
    let next = open(true)?;
    next.key(48, true)?;
    next.key(48, false)?;
    let text = wait(|| read().filter(|t| t.len() >= 2));
    if text != "Ab" {
        return Err("modifier_not_released");
    }
    eprintln!("lowercase after disconnect verified");
    drop(next);
    let mut abrupt = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "abrupt_client", "--nocapture"])
        .env("LAB_COMPOSITOR", kwin.to_string())
        .env("LAB_EDITOR", editor.to_string())
        .spawn()
        .unwrap();
    wait(|| std::path::Path::new("requested").exists().then_some(()));
    thread::sleep(Duration::from_millis(550));
    dialog(kde, true);
    assert!(abrupt.wait().unwrap().success());
    assert_eq!(read().as_deref(), Some("AbA"));
    let last = open(true)?;
    last.key(48, true)?;
    last.key(48, false)?;
    wait(|| (read().as_deref() == Some("AbAb")).then_some(()));
    eprintln!("lowercase after abrupt exit verified");
    focus::check(&last, desktop, editor, kwin)?;
    desktop.editable(editor)?.activate("Save")?;
    wait(|| (fs::read("editor.txt").ok()?.as_slice() == b"AbAb\n").then_some(()));
    Ok(())
}

#[test]
#[ignore = "private subprocess of isolated_kwin"]
fn abrupt_client() {
    if env::var("BDESK_DISPOSABLE").as_deref() != Ok("1") {
        panic!("isolated guest required");
    }
    let kwin: u32 = env::var("LAB_COMPOSITOR").unwrap().parse().unwrap();
    let editor: u32 = env::var("LAB_EDITOR").unwrap().parse().unwrap();
    let bus = Connection::session().unwrap();
    assert_eq!(pid(&bus, "org.kde.KWin"), Some(kwin));
    let args = fs::read(format!("/proc/{kwin}/cmdline")).unwrap();
    assert!(args.split(|b| *b == 0).any(|a| a == b"--virtual"));
    assert!(args.split(|b| *b == 0).any(|a| a == b"wayland-bdesk-lab"));
    let desktop = bdesk::accessibility::Desktop::connect().unwrap();
    let client = remote::Keyboard::create().unwrap();
    client
        .start(|| fs::File::create_new("requested").map(drop).unwrap())
        .unwrap();
    wait(|| desktop.editable(editor).ok());
    client.key(42, true).unwrap();
    client.key(30, true).unwrap();
    client.key(30, false).unwrap();
    wait(|| (desktop.editable(editor).ok()?.text().ok()?.as_str() == "AbA").then_some(()));
    // Skip Rust destructors. The portal sees only connection loss.
    std::process::exit(0)
}
#[path = "kwin/dialog.rs"]
mod prompt;
use prompt::dialog;
