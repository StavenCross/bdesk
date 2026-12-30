//! KWin starts its own XWayland and passes that display only to this child.
#[path = "xwayland/cli.rs"]
mod cli;
#[path = "xwayland/clipboard.rs"]
mod clipboard;
mod support;
use std::{
    env, fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use zbus::blocking::{Connection, Proxy};
#[test]
#[ignore = "disposable virtual Wayland compositor"]
fn isolated_xwayland() {
    lab("desktop");
}
#[test]
#[ignore = "packaged viewer in a disposable virtual KWin session"]
fn isolated_wayland_clipboard() {
    assert!(
        option_env!("BDESK_TEST_BIN").is_some(),
        "supply the staged executable at build time"
    );
    lab("clipboard");
}
fn lab(case: &str) {
    let dir = tempfile::Builder::new()
        .prefix("bdesk-xwayland-")
        .tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap())
        .unwrap();
    let exe = env::current_exe().unwrap();
    let result = Command::new("/usr/bin/dbus-run-session")
        .env_clear()
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("XDG_SESSION_TYPE", "wayland")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .env("BDESK_LAB", "xwayland")
        .env("BDESK_CASE", case)
        .args([
            "--",
            "/usr/bin/kwin_wayland",
            "--virtual",
            "--xwayland",
            "--width",
            "1376",
            "--height",
            "824",
            "--no-kactivities",
            "--no-lockscreen",
            "--no-global-shortcuts",
            "--socket",
            "wayland-guest",
            "--exit-with-session",
        ])
        .arg(format!(
            "'{}' --ignored --exact xwayland_client --nocapture",
            exe.display()
        ))
        .status()
        .unwrap();
    assert!(result.success());
    assert!(dir.path().join("passed").is_file());
}
#[track_caller]
fn wait<T>(mut get: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = get() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "guest wait");
        thread::sleep(Duration::from_millis(30));
    }
}
#[test]
#[ignore = "only invoked inside virtual guest"]
fn xwayland_client() {
    use x11rb::{connection::Connection as _, protocol::xproto::ConnectionExt};
    let root = env::current_dir().unwrap();
    assert_eq!(env::var("BDESK_LAB").as_deref(), Ok("xwayland"));
    assert_eq!(env::var_os("HOME").unwrap(), root);
    assert_eq!(env::var_os("XDG_RUNTIME_DIR").unwrap(), root);
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("bdesk-xwayland-")
    );
    let bus = Connection::session().unwrap();
    let daemon = Proxy::new(
        &bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .unwrap();
    let compositor: u32 = daemon
        .call("GetConnectionUnixProcessID", &("org.kde.KWin",))
        .unwrap();
    let args = fs::read(format!("/proc/{compositor}/cmdline")).unwrap();
    for required in ["--virtual", "--xwayland", "wayland-guest"] {
        assert!(args.split(|b| *b == 0).any(|a| a == required.as_bytes()));
    }
    let (x, index) = x11rb::connect(None).unwrap();
    let screen = &x.setup().roots[index];
    assert_eq!(
        (screen.width_in_pixels, screen.height_in_pixels),
        (1376, 824)
    );
    if env::var("BDESK_CASE").as_deref() == Ok("clipboard") {
        clipboard::exercise(&x, screen.root);
        fs::File::create_new("passed").unwrap();
        return;
    }
    let mut launcher = Command::new("/usr/libexec/at-spi-bus-launcher")
        .arg("--launch-immediately")
        .spawn()
        .unwrap();
    let desktop = wait(|| bdesk::accessibility::Desktop::connect().ok());
    let mut registry = Command::new("/usr/libexec/at-spi2-registryd")
        .spawn()
        .unwrap();
    fs::write("note.txt", b"").unwrap();
    let launch = |file: &str| {
        Command::new("/usr/bin/kwrite")
            .env("QT_QPA_PLATFORM", "xcb")
            .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
            .arg(file)
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut editor = launch("note.txt");
    let active = wait(|| desktop.editable(editor.id()).ok());
    assert!(active.text().unwrap().is_empty());
    let window = x.get_input_focus().unwrap().reply().unwrap().focus;
    assert!(window > 1);
    eprintln!("guest XWayland editor active");
    use bdesk::directed::Window;
    assert!(Window::focused(&x, std::process::id()).is_err());
    let target = Window::focused(&x, editor.id()).unwrap();
    let pointer = || {
        let p = x.query_pointer(screen.root).unwrap().reply().unwrap();
        (p.root_x, p.root_y, p.mask)
    };
    let original = pointer();
    let layer = std::sync::Arc::new(std::sync::Mutex::new(
        bdesk::indicator::Badge::show("Virtual-0", "Fixture", "key").unwrap(),
    ));
    let acknowledged = bdesk::indicator::Live::new(&layer);
    acknowledged.check().unwrap();
    drop(layer);
    assert_eq!(
        target.key(&x, b'z', || acknowledged.check()),
        Err("indicator_unavailable")
    );
    // Model authority loss after resolving the keyboard mapping and target.
    assert_eq!(target.key(&x, b'z', || Err("stopped")), Err("stopped"));
    assert_eq!(active.text().unwrap(), "");
    target.key(&x, b'a', || Ok(())).unwrap();
    wait(|| (active.text().ok()?.as_str() == "a").then_some(()));
    for _ in 0..40 {
        target.key(&x, b'b', || Ok(())).unwrap();
    }
    wait(|| (active.text().ok()?.len() == 41).then_some(()));
    let (x0, y0, _, _) = active.bounds().unwrap();
    let start = (x0 + 80, y0 + 8);
    let end = (x0 + 135, y0 + 8);
    assert_eq!(
        target.gesture(&x, start, Some(end), || acknowledged.check()),
        Err("indicator_unavailable")
    );
    assert_eq!(
        target.gesture(&x, start, Some(end), || Err("stopped")),
        Err("stopped")
    );
    assert_eq!(active.selection(), Err("selection_empty"));
    target.gesture(&x, start, Some(end), || Ok(())).unwrap();
    wait(|| active.selection().ok().filter(|(a, b)| a < b));
    target.gesture(&x, start, None, || Ok(())).unwrap();
    wait(|| matches!(active.selection(), Err("selection_empty")).then_some(()));
    assert_eq!(pointer(), original);
    active.activate("Save").unwrap();
    wait(|| {
        (fs::read_to_string("note.txt").ok()? == format!("a{}\n", "b".repeat(40))).then_some(())
    });
    eprintln!(
        "verified keyboard, drag and click, unchanged physical pointer and exact saved bytes"
    );
    fs::write("other.txt", b"").unwrap();
    let mut second = launch("other.txt");
    let replacement = wait(|| desktop.editable(second.id()).ok());
    assert_eq!(target.key(&x, b'c', || Ok(())), Err("foreground_changed"));
    assert_eq!(
        target.gesture(&x, start, None, || Ok(())),
        Err("foreground_changed")
    );
    assert!(replacement.text().unwrap().is_empty());
    assert_eq!(
        active.text().unwrap().trim_end(),
        format!("a{}", "b".repeat(40))
    );
    for child in [&mut second, &mut editor] {
        let quit = Proxy::new(
            &bus,
            format!("org.kde.kwrite-{}", child.id()),
            "/kwrite/MainWindow_1/actions/file_quit",
            "org.qtproject.Qt.QAction",
        )
        .unwrap();
        let _: () = quit.call("trigger", &()).unwrap();
        wait(|| child.try_wait().ok().flatten());
    }
    // Run only after the guest bus, process, socket and X screen checks above.
    // Never infer foreground authority from accessibility alone after wake.
    let power = |action: &str| {
        assert_eq!(env::var("WAYLAND_DISPLAY").unwrap(), "wayland-guest");
        let output = Command::new("/usr/bin/kscreen-doctor")
            .args(["--dpms", action])
            .env("QT_QPA_PLATFORM", "wayland")
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let set = |mode: &str| {
        power(mode);
        wait(|| {
            (power("show").trim() == format!("dpms mode for screen Virtual-0: {mode}"))
                .then_some(())
        });
    };
    assert_eq!(power("show").trim(), "dpms mode for screen Virtual-0: on");
    set("off");
    let widget = |pid: u32, iface: &'static str| {
        Proxy::new(
            &bus,
            format!("org.kde.kwrite-{pid}"),
            "/kwrite/MainWindow_1",
            iface,
        )
        .unwrap()
    };
    let close = |mut editor: std::process::Child| {
        let window = widget(editor.id(), "org.qtproject.Qt.QWidget");
        assert!(window.call::<_, _, bool>("close", &()).unwrap());
        wait(|| editor.try_wait().ok().flatten());
    };
    // Read directly. The proxy's property cache may predate the power change.
    let qt = |pid| {
        let value: zbus::zvariant::OwnedValue = widget(pid, "org.freedesktop.DBus.Properties")
            .call("Get", &("org.qtproject.Qt.QWidget", "isActiveWindow"))
            .ok()?;
        bool::try_from(value).ok()
    };
    let probe = launch("other.txt");
    let pid = probe.id();
    wait(|| qt(pid));
    // Sample a settled guest window, not just its initial D-Bus registration.
    thread::sleep(Duration::from_millis(500));
    assert_eq!(power("show").trim(), "dpms mode for screen Virtual-0: off");
    let sample = |phase: &str| {
        let focused = Window::focused(&x, pid).is_ok();
        let active = qt(pid).unwrap();
        let editable = desktop.editable(pid).is_ok();
        eprintln!("guest {phase} x_focus={focused} qt_active={active} editable={editable}");
        focused
    };
    assert!(!sample("asleep"), "guest unexpectedly retained X focus");
    set("on");
    thread::sleep(Duration::from_millis(500));
    sample("restored");
    assert!(fs::read("other.txt").unwrap().is_empty());
    close(probe);
    let fresh = launch("other.txt");
    wait(|| {
        qt(fresh.id())?.then_some(())?;
        Window::focused(&x, fresh.id()).ok()?;
        desktop.editable(fresh.id()).ok()
    });
    eprintln!("guest fresh launch after wake passed all focus checks");
    close(fresh);
    cli::exercise(&bus, set);
    for child in [&mut registry, &mut launcher] {
        let _ = child.kill();
        let _ = child.wait();
    }
    fs::File::create_new("passed").unwrap();
}
