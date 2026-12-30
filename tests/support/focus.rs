//! Sample only the disposable editor launched by the personal trial.
use std::{process::Command, thread, time::Duration};
use zbus::blocking::{Connection, Proxy};

pub fn during<T>(service: u32, run: impl FnOnce() -> T) -> (T, bool, usize) {
    // Query only the service's direct children, never the user's other windows.
    let output = Command::new("/usr/bin/pgrep")
        .args(["-P", &service.to_string(), "-x", "kwrite"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let pid = String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse::<u32>()
        .unwrap();
    let bus = Connection::session().unwrap();
    let widget = Proxy::new(
        &bus,
        format!("org.kde.kwrite-{pid}"),
        "/kwrite/MainWindow_1",
        "org.freedesktop.DBus.Properties",
    )
    .unwrap();
    let active = || {
        widget
            .call::<_, _, zbus::zvariant::OwnedValue>(
                "Get",
                &("org.qtproject.Qt.QWidget", "isActiveWindow"),
            )
            .ok()
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false)
    };
    assert!(active());
    let (value, uninterrupted, count) = thread::scope(|scope| {
        let (send, rx) = std::sync::mpsc::channel();
        let sample = scope.spawn(move || {
            let mut count = 0;
            let mut uninterrupted = true;
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(10))
            {
                count += 1;
                uninterrupted &= active();
            }
            (uninterrupted, count)
        });
        let value = run();
        send.send(()).unwrap();
        let (uninterrupted, count) = sample.join().unwrap();
        (value, uninterrupted, count)
    });
    (value, uninterrupted && active(), count)
}
