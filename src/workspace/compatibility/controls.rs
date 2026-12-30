use super::*;
#[test]
#[ignore = "isolated native toolkit controls"]
fn common_controls() {
    let mut qt = start("Fixture");
    chord(&qt, &[9]);
    let desktop = Desktop::on_address(&qt.bus).unwrap();
    let pid = qt
        .children
        .0
        .iter()
        .find_map(|c| {
            std::fs::read_link(format!("/proc/{}/exe", c.id()))
                .is_ok_and(|p| p == std::path::Path::new("/usr/bin/kwrite"))
                .then_some(c.id())
        })
        .unwrap();
    let scan = desktop.controls(pid).unwrap();
    let new = scan.iter().find(|c| c.name == "New").unwrap();
    assert!(desktop.control_bounds(pid, new).is_ok());
    let gtk = qt
        .spawn(qt.command("/usr/bin/gtk3-widget-factory"))
        .unwrap();
    let buttons = wait(
        || desktop.controls(gtk).ok().filter(|b| !b.is_empty()),
        "gtk_ready",
    )
    .unwrap();
    let checkbox = buttons
        .iter()
        .find(|c| c.role == "checkbox" && c.enabled)
        .expect("GTK checkbox");
    let focus = |target| bdesk::directed::Window::focused(&qt.x, target).map(drop);
    wait(|| focus(gtk).ok(), "gtk_focus").unwrap();
    assert!(desktop.press(pid, new, || focus(pid)).is_err());
    assert!(desktop.press(gtk, checkbox, || Err("revoked")).is_err());
    desktop.press(gtk, checkbox, || focus(gtk)).unwrap();
    wait(
        || {
            desktop
                .controls(gtk)
                .ok()?
                .iter()
                .find(|c| c.same_control(checkbox) && c.checked != checkbox.checked)
                .map(|_| ())
        },
        "checked",
    )
    .unwrap();
    assert!(
        desktop
            .press(gtk, checkbox, || panic!("stale checkbox"))
            .is_err()
    );
}
