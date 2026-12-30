//! Disposable GTK controls on one private connection. No visible user desktop.
use super::*;
use crate::workspace::backend::{Backend, Target};

#[test]
#[ignore = "isolated GTK3 builder preview on a staged private workspace"]
fn bounded_native_collections() {
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let file = ws.dir.path().join("example.ui");
    let xml = include_str!("collections.ui");
    let rows = (0..640)
        .map(|i| format!(r#"<row><col id="0">Example {i}</col></row>"#))
        .collect::<String>();
    fs::write(&file, xml.replace("</data>", &format!("{rows}</data>"))).unwrap();
    let mut command = ws.command("/usr/bin/gtk-builder-tool");
    command.args(["preview", "--id=test"]).arg(&file);
    let pid = ws.spawn(command).unwrap();
    let focus = || bdesk::directed::Window::focused(&ws.x, pid).map(drop);
    wait(|| focus().ok(), "preview").unwrap();
    let scan = || desktop.controls(pid).unwrap();
    let rows = wait(
        || desktop.controls(pid).ok().filter(|v| !v.is_empty()),
        "bounded_scan",
    )
    .unwrap();
    assert!(rows.len() < 128 && rows[0].truncated);
    let last = desktop.control_page(pid, false, false, 640).unwrap();
    assert!(!last.more_children);
    let end = last
        .controls
        .iter()
        .find(|c| c.name == "Example 639")
        .unwrap();
    assert_eq!(
        desktop.read_entry(pid, end, "").unwrap()["text"],
        "Example 639"
    );
    assert!(desktop.inspect(pid, false, end).is_ok());
    assert!(last.controls.iter().all(|c| c.name != "Ready"));
    let label = rows
        .iter()
        .find(|c| c.role == "label" && c.name == "Ready")
        .unwrap();
    assert_eq!(desktop.read_entry(pid, label, "").unwrap()["text"], "Ready");
    let text = rows.iter().find(|c| c.role == "text").unwrap();
    assert_eq!(
        desktop.read_entry(pid, text, "").unwrap()["text"],
        "Synthetic result"
    );
    assert!(
        desktop
            .edit_entry(pid, text, "type", "Invalid", || panic!("read-only"))
            .is_err()
    );
    assert!(
        !rows
            .iter()
            .any(|c| c.role == "entry" || c.name.contains("Synthetic hidden"))
    );
    let disabled = rows
        .iter()
        .find(|c| c.role == "spin button" && !c.enabled)
        .unwrap();
    assert!(
        desktop
            .change_control(
                pid,
                disabled,
                "set-value",
                "1",
                || panic!("disabled"),
                || Ok(())
            )
            .is_err()
    );
    for (role, value) in [("slider", "5"), ("spin button", "8")] {
        let controls = scan();
        let c = controls
            .iter()
            .find(|c| c.role == role && c.enabled)
            .unwrap();
        assert!(
            desktop
                .change_control(pid, c, "set-value", "300", focus, || Ok(()))
                .is_err()
        );
        let result = desktop
            .change_control(pid, c, "set-value", value, focus, || Ok(()))
            .unwrap();
        assert_eq!(result["value"], value.parse::<f64>().unwrap());
    }
    let cells = rows
        .iter()
        .filter(|c| c.role == "table cell" && c.name == "Second")
        .collect::<Vec<_>>();
    assert_eq!(cells.len(), 2);
    assert!(!cells[0].same_control(cells[1]));
    let context = desktop.details(cells[1], &mut Vec::new());
    assert_eq!(context["row"], 2);
    assert_eq!(context["column"], 0);
    assert_eq!(
        desktop.read_entry(pid, cells[1], "").unwrap()["text"],
        "Second"
    );
    desktop
        .change_control(pid, cells[1], "choose", "", focus, || Ok(()))
        .unwrap();
    let selection = scan();
    assert!(
        selection
            .iter()
            .any(|c| c.same_control(cells[1]) && c.selected == Some(true))
    );
}

#[test]
#[ignore = "GTK3 dropdown and named list in a disposable workspace"]
fn choose_named_option_without_activation() {
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let file = ws.dir.path().join("example.ui");
    fs::write(&file, include_str!("collections.ui")).unwrap();
    let mut command = ws.command("/usr/bin/gtk-builder-tool");
    command.args(["preview", "--id=test"]).arg(&file);
    let pid = ws.spawn(command).unwrap();
    let focus = || bdesk::directed::Window::focused(&ws.x, pid).map(drop);
    wait(|| focus().ok(), "preview").unwrap();
    let find = |role: &str, name: &str| {
        wait(
            || {
                desktop
                    .controls(pid)
                    .ok()?
                    .into_iter()
                    .find(|c| c.role == role && (name.is_empty() || c.name == name))
            },
            "find_control",
        )
        .unwrap()
    };
    let item = find("list item", "Beta");
    desktop
        .change_control(pid, &item, "choose", "", focus, || Ok(()))
        .unwrap();
    assert_eq!(find("list item", "Beta").selected, Some(true));
    let combo = find("combo box", "");
    let mut actions = Vec::new();
    desktop.details(&combo, &mut actions);
    assert!(actions.contains(&"options"));
    let options = desktop.options(pid, &combo).unwrap();
    let option = options.iter().find(|o| o.name == "South").unwrap();
    desktop
        .change_control(pid, option, "choose", "", focus, || Ok(()))
        .unwrap();
    let fresh = find("combo box", "South");
    let options = desktop.options(pid, &fresh).unwrap();
    assert!(
        options
            .iter()
            .any(|o| o.name == "South" && o.selected == Some(true))
    );
}
