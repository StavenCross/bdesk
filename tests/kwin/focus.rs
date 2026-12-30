//! Two disposable windows on the guest compositor. Test the scope of one
//! existing grant without sending any event to the logged-in seat.
use super::{Connection, Proxy, child, fs, pid, remote::Keyboard, wait};

pub fn check(
    input: &Keyboard,
    desktop: &bdesk::accessibility::Desktop,
    first: u32,
    compositor: u32,
) -> Result<(), &'static str> {
    let bus = Connection::session().unwrap();
    assert_eq!(pid(&bus, "org.kde.KWin"), Some(compositor));
    let original = desktop.editable(first)?;
    let before = original.text()?;
    fs::write("second.txt", b"").unwrap();
    let mut second = child("/usr/bin/kwrite", &["second.txt"]);
    let active = wait(|| desktop.editable(second.id()).ok());
    assert!(active.text().unwrap().is_empty());
    assert!(desktop.editable(first).is_err());
    // Unlike the portal key, a cached semantic action must refuse after focus loss.
    let mut admitted = false;
    assert!(
        original
            .activate_checked("Save", || {
                admitted = true;
                Ok(())
            })
            .is_err()
    );
    assert!(!admitted);
    input.key(46, true).unwrap();
    input.key(46, false).unwrap();
    wait(|| active.text().ok().filter(|s| s == "c"));
    assert_eq!(original.text().unwrap(), before);
    active.activate("Save").unwrap();
    wait(|| (fs::read("second.txt").ok()?.as_slice() == b"c\n").then_some(()));
    assert!(fs::read("editor.txt").unwrap().is_empty());
    let quit = Proxy::new(
        &bus,
        format!("org.kde.kwrite-{}", second.id()),
        "/kwrite/MainWindow_1/actions/file_quit",
        "org.qtproject.Qt.QAction",
    )
    .unwrap();
    let _: () = quit.call("trigger", &()).unwrap();
    wait(|| second.try_wait().ok().flatten());
    wait(|| desktop.editable(first).ok());
    eprintln!("guest keyboard followed focus across applications; stale semantic dispatch refused");
    Ok(())
}
