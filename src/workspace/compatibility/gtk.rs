//! Exercise a second toolkit without sending keys, using the clipboard or
//! adding a generic application command to the agent interface.
use super::*;
use crate::workspace::backend::{Backend, Target};
use bdesk::{accessibility::TextToolkit, directed::Window};

#[test]
#[ignore = "disposable private X server, staged window manager and GTK3 YAD"]
fn gtk_semantic_pair() {
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let launch = |ws: &mut Workspace| {
        let mut cmd = ws.command("/usr/bin/yad");
        cmd.args(["--entry", "--text=Fixture", "--button=Finish:0"])
            .stdout(Stdio::piped());
        let pid = ws.spawn(cmd).unwrap();
        let editor = wait(
            || {
                Window::focused(&ws.x, pid).ok()?;
                desktop.editable(pid).ok()
            },
            "gtk_ready",
        )
        .unwrap();
        (pid, editor)
    };
    let (first, original) = launch(&mut ws);
    let (second, other) = launch(&mut ws);
    assert_ne!(first, second);
    // Even an active, otherwise identical editor cannot replace the old peer.
    assert!(matches!(
        desktop.bound_editor(second, Some(&original.application())),
        Err("different_app")
    ));
    assert!(Window::focused(&ws.x, first).is_err());
    assert!(
        original
            .replace_checked("Wrong", || panic!("inactive dispatch"))
            .is_err()
    );
    assert_eq!(original.text().unwrap(), "");
    let finish = |pid, expected: &str| {
        let editor = wait(
            || {
                Window::focused(&ws.x, pid).ok()?;
                desktop.editable(pid).ok()
            },
            "gtk_refocus",
        )
        .unwrap();
        editor.replace(expected).unwrap();
        assert_eq!(editor.text().unwrap(), expected);
        if expected.contains('🦀') {
            assert_eq!(
                editor.append_checked(TextToolkit::Qt, expected, "!", || panic!("wrong offset")),
                Err("character_count_changed")
            );
        }
        editor
            .append_checked(TextToolkit::Gtk3, expected, " café 🧪", || Ok(()))
            .unwrap();
        editor
            .append_checked(
                TextToolkit::Gtk3,
                &format!("{expected} café 🧪"),
                "!",
                || Ok(()),
            )
            .unwrap();
        assert_eq!(editor.text().unwrap(), format!("{expected} café 🧪!"));
        editor.activate("Finish").unwrap();
    };
    assert_eq!(other.text().unwrap(), "");
    finish(second, "Second 🦀");
    finish(first, "First");
    for (pid, expected) in [(first, "First café 🧪!"), (second, "Second 🦀 café 🧪!")] {
        let child = ws.children.0.iter_mut().find(|c| c.id() == pid).unwrap();
        assert!(
            wait(|| child.try_wait().ok().flatten(), "gtk_exit")
                .unwrap()
                .success()
        );
        let mut value = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut value)
            .unwrap();
        assert_eq!(value.trim_end(), expected);
    }
}

#[test]
#[ignore = "isolated editable GTK3 text view with a synthetic document"]
fn gtk_multiline_controls() {
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let file = ws.dir.path().join("fixture.txt");
    fs::write(&file, "First line\nSecond Ω").unwrap();
    let mut cmd = ws.command("/usr/bin/yad");
    cmd.args(["--text-info", "--editable", "--filename"])
        .arg(&file)
        .stdin(Stdio::null());
    let pid = ws.spawn(cmd).unwrap();
    let get = || {
        wait(
            || {
                Window::focused(&ws.x, pid).ok()?;
                desktop
                    .controls(pid)
                    .ok()?
                    .into_iter()
                    .find(|c| c.role == "entry")
            },
            "gtk_text_view",
        )
        .unwrap()
    };
    let read = || desktop.read_entry(pid, &get(), "").unwrap();
    let edit = |op, value: &str| {
        desktop
            .edit_entry(pid, &get(), op, value, || Ok(()))
            .unwrap()
    };
    assert_eq!(read()["text"], "First line\nSecond Ω");
    edit("select", "0:5");
    assert_eq!(read()["selected_text"], "First");
    // Simulate outside input only on the fixture's authenticated X server.
    chord(&ws, &[38]);
    wait(
        || (read()["text"] == "a line\nSecond Ω").then_some(()),
        "outside_edit",
    )
    .unwrap();
    edit("select", "1:1");
    edit("insert", " revised");
    edit("append", "\nThird 🦀");
    assert_eq!(read()["text"], "a revised line\nSecond Ω\nThird 🦀");
    edit("type", &("x".repeat(1024) + "tail Ω"));
    let page = read();
    assert_eq!(page["next_range"], "1024:1030");
    let tail = desktop
        .read_entry(pid, &get(), page["next_range"].as_str().unwrap())
        .unwrap();
    assert_eq!(tail["text"], "tail Ω");
    assert!(tail.get("next_range").is_none());
    edit("select", "1025:1025");
    assert_eq!(
        desktop.read_entry(pid, &get(), "caret").unwrap()["text"],
        "ail Ω"
    );
    assert_eq!(read()["caret"], 1025);
    assert_eq!(
        desktop.read_entry(pid, &get(), "0:1025").unwrap_err(),
        "invalid_range"
    );
    edit("type", "");
    assert_eq!(read()["text"], "");
}

#[test]
#[ignore = "isolated GTK4 and Libadwaita fixture requires PyGObject"]
fn adwaita_control_states() {
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let mut cmd = ws.command("/usr/bin/python3");
    cmd.args([
        "-c",
        r#"
import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gtk
app = Adw.Application(application_id="org.example.WidgetTest")
def create(app):
    window = Adw.ApplicationWindow(application=app, title="Example")
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    window.set_content(box)
    result = Gtk.Label(label="Before")
    group = Gtk.Box()
    entry = Gtk.Entry()
    group.append(entry)
    entry.connect("changed", lambda field: result.set_label("Changed"))
    button = Gtk.Button(label="Apply")
    def apply(widget):
        group.set_sensitive(False)
        result.set_label("After")
        widget.set_sensitive(False)
    button.connect("clicked", apply)
    for item in (button, Gtk.Button(label="Disabled", sensitive=False), result,
                 group, Gtk.PasswordEntry(), Gtk.ToggleButton(label="Pin"), Gtk.Switch(tooltip_text="Power")):
        box.append(item)
    window.present()
app.connect("activate", create)
app.run([])
"#,
    ]);
    let pid = ws.spawn(cmd).unwrap();
    let focus = || Window::focused(&ws.x, pid).map(drop);
    let rows = wait(
        || {
            focus().ok()?;
            desktop
                .controls(pid)
                .ok()
                .filter(|v| v.iter().any(|c| c.name == "Apply"))
        },
        "adwaita",
    )
    .unwrap();
    let find = |role: &str, name: &str| {
        rows.iter()
            .find(|c| c.role == role && c.name == name)
            .unwrap()
    };
    let enabled = find("button", "Apply");
    let disabled = find("button", "Disabled");
    assert!(!disabled.enabled);
    assert!(desktop.press(pid, disabled, || panic!("disabled")).is_err());
    assert!(enabled.enabled);
    let entries: Vec<_> = rows.iter().filter(|c| c.role == "entry").collect();
    assert_eq!(entries.len(), 1);
    desktop
        .edit_entry(pid, entries[0], "type", "Example", focus)
        .unwrap();
    assert_eq!(
        desktop.read_entry(pid, entries[0], "").unwrap()["text"],
        "Example"
    );
    let pin = find("toggle", "Pin");
    desktop.press(pid, pin, focus).unwrap();
    let pin_state = |checked| {
        wait(
            || {
                desktop
                    .controls(pid)
                    .ok()?
                    .into_iter()
                    .find(|c| c.name == "Pin" && c.role == "toggle" && c.checked == checked)
            },
            "toggle_effect",
        )
        .unwrap()
    };
    let pinned = pin_state(true);
    assert!(desktop.press(pid, pin, || panic!("stale toggle")).is_err());
    desktop.press(pid, &pinned, focus).unwrap();
    pin_state(false);
    desktop.press(pid, enabled, focus).unwrap();
    wait(
        || {
            desktop
                .controls(pid)
                .ok()?
                .into_iter()
                .find(|c| c.name == "After")
        },
        "effect",
    )
    .unwrap();
    assert!(
        desktop
            .press(pid, enabled, || panic!("disabled after scan"))
            .is_err()
    );
    let stale = desktop.edit_entry(pid, entries[0], "type", "Unexpected", focus);
    let fresh = desktop.controls(pid).unwrap();
    assert!(fresh.iter().any(|c| c.name == "After"));
    assert_eq!(stale, Err("control_changed"));
    assert!(fresh.iter().any(|c| c.role == "entry" && !c.enabled));
    let switch = find("toggle", "Power");
    desktop.press(pid, switch, focus).unwrap();
    wait(
        || {
            desktop
                .controls(pid)
                .ok()?
                .into_iter()
                .find(|c| c.name == "Power" && c.checked)
        },
        "switch",
    )
    .unwrap();
}
