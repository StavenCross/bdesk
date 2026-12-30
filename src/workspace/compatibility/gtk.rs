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
    edit("type", "");
    assert_eq!(read()["text"], "");
}
