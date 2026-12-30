//! Only the unit manager is real. All window and application traffic stays in the guest.
use super::*;
use bdesk::accessibility::Desktop;
use std::io::Write;
#[test]
#[ignore = "transient user service under disposable virtual KWin"]
fn isolated_editor_lifetime() {
    lab("lifetime")
}

fn manager(tool: &str) -> Command {
    let mut cmd = Command::new(tool);
    cmd.env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env(
            "XDG_RUNTIME_DIR",
            format!("/run/user/{}", rustix::process::getuid().as_raw()),
        )
        .arg("--user");
    cmd
}
pub(super) fn exercise(bus: &Connection) {
    bus.object_server()
        .at("/ScreenSaver", output::Unlocked)
        .unwrap();
    bus.request_name("org.freedesktop.ScreenSaver").unwrap();
    let active: String = Proxy::new(bus, "org.kde.KWin", "/KWin", "org.kde.KWin")
        .unwrap()
        .call("activeOutputName", &())
        .unwrap();
    let other = match active.as_str() {
        "Virtual-0" => "Virtual-1",
        "Virtual-1" => "Virtual-0",
        _ => panic!(),
    };
    assert!(
        Command::new("/usr/bin/kscreen-doctor")
            .args([
                format!("output.{active}.priority.1"),
                format!("output.{other}.priority.2")
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
    let root = env::current_dir().unwrap();
    let unit = format!("bdesk-lifetime-{}.service", std::process::id());
    let mut start = manager("/usr/bin/systemd-run");
    start.args([
        "--collect",
        "--quiet",
        "--service-type=exec",
        "--property=RuntimeMaxSec=25",
        "--property=LimitCORE=0",
        "--property=StandardOutput=null",
        "--property=StandardError=null",
        "--property=PartOf=graphical-session.target",
        "--unit",
        &unit,
        "/usr/bin/env",
        "-i",
    ]);
    // The guest process has an empty, synthetic environment created by lab().
    for key in [
        "HOME",
        "XDG_RUNTIME_DIR",
        "XDG_CURRENT_DESKTOP",
        "KDE_SESSION_VERSION",
        "XDG_SESSION_TYPE",
        "WAYLAND_DISPLAY",
        "DBUS_SESSION_BUS_ADDRESS",
        "LANG",
        "PATH",
        "LIBGL_ALWAYS_SOFTWARE",
    ] {
        start.arg(format!("{key}={}", env::var(key).unwrap()));
    }
    assert!(
        start
            .args(["BDESK_SERVICE=personal", support::BIN, "personal", "serve"])
            .status()
            .unwrap()
            .success()
    );
    let ctl = |args: &[&str]| {
        let out = manager("/usr/bin/systemctl")
            .args(args)
            .arg(&unit)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let server: u32 = ctl(&["show", "-p", "MainPID", "--value"]).parse().unwrap();
    let call = |args: &[&str], text: &str| {
        let mut c = Command::new(support::BIN)
            .arg("personal")
            .args(args)
            .env("HERMES_SESSION_ID", "test")
            .env("HERMES_PROFILE_NAME", "fixture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
        let result = c.wait_with_output().unwrap();
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };
    wait(|| (call(&["status"], "")["status"] == "verified").then_some(()));
    let ok = |args: &[&str], text: &str| {
        let value = call(args, text);
        assert_eq!(value["status"], "verified", "{} {}", args[0], value["code"]);
        value["data"].clone()
    };
    ok(&["checkout"], "");
    // A keyboard shortcut must identify a window before any portal is opened.
    assert_eq!(
        call(&["pointer", "desktop", "shortcut:a"], "")["code"],
        "window_required"
    );
    let file = root.join("sample $HOME.txt");
    let new = ok(&["new", file.to_str().unwrap()], "");
    let text = "unsaved";
    ok(&["type", new["ref"].as_str().unwrap()], text);
    let out = Command::new("/usr/bin/pgrep")
        .args(["-P", &server.to_string(), "-x", "kwrite"])
        .output()
        .unwrap();
    let editor: u32 = String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let desktop = Desktop::connect().unwrap();
    let field = desktop.editable(editor).unwrap();
    assert_eq!(field.text().unwrap(), text);
    let group = |pid| fs::read(format!("/proc/{pid}/cgroup")).unwrap();
    let same = group(editor) == group(server);
    // A catalog application needs the same independent lifetime as the note.
    ok(&["app", "launch", "gtk3-widget-factory"], "");
    let catalog = wait(|| {
        let out = Command::new("/usr/bin/pgrep")
            .args(["-P", &server.to_string(), "-x", "gtk3-widget-fac"])
            .output()
            .ok()?;
        String::from_utf8(out.stdout)
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    });
    let catalog_same = group(catalog) == group(server);
    eprintln!("editor_in_controller_unit={same}");
    assert_eq!(
        ctl(&["show", "-p", "MainPID", "--value"]),
        server.to_string()
    );
    ctl(&["stop"]);
    assert!(!std::path::Path::new(&format!("/proc/{server}")).exists());
    assert_eq!(field.text().unwrap(), text);
    assert!(fs::read(file).unwrap().is_empty());
    assert!(!same);
    assert!(!catalog_same);
    assert!(std::path::Path::new(&format!("/proc/{catalog}")).exists());
}
