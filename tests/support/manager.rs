//! A manager crash must not discard an editor or preserve a stale checkout.
use super::*;
use std::path::{Path, PathBuf};

// Run the service itself from a disposable copy. Never edit a candidate.
pub fn copy_package(root: &Path) -> PathBuf {
    let source = Path::new(BIN).parent().unwrap().parent().unwrap();
    for name in ["native", "bin", "SHA256SUMS"] {
        assert!(
            Command::new("/usr/bin/cp")
                .arg("-a")
                .arg(source.join(name))
                .arg(root)
                .status()
                .unwrap()
                .success()
        );
    }
    root.join("bin/bdesk")
}

pub fn recover(
    service: &std::process::Child,
    file: &std::path::Path,
    reference: &str,
    call: impl Fn(&[&str]) -> Value,
) {
    use rustix::process::{Signal, pidfd_send_signal};
    let root = file.parent().unwrap();
    let native = bdesk::package::native().unwrap_or_else(|| root.join("native"));
    let wm = native.join("usr/bin/openbox");
    pidfd_send_signal(display::fixture_child(service, &wm), Signal::KILL).unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let data = &call(&["status"])["data"];
        if data["loss"] == "private_manager_lost" {
            assert_eq!(data["control"]["owner"], "stopped");
            assert_eq!(data["running"], true);
            break;
        }
        assert!(Instant::now() < until, "manager loss missing");
        thread::sleep(Duration::from_millis(25));
    }
    let endpoint = file
        .parent()
        .unwrap()
        .join(bdesk::package::PRIVATE)
        .join(bdesk::package::endpoint("view"));
    let mut viewer = BufReader::new(UnixStream::connect(endpoint).unwrap());
    writeln!(viewer.get_mut(), r#""Take""#).unwrap();
    let mut line = String::new();
    viewer.read_line(&mut line).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap()["code"],
        "private_manager_lost"
    );
    assert_eq!(call(&["checkout"])["status"], "refused");
    assert_eq!(call(&["save", reference])["status"], "refused");
    assert_eq!(call(&["handback"])["status"], "verified");
    if bdesk::package::PACKAGED {
        let lib = root.join("native/usr/lib64/libobt.so.2");
        let original = root.join("held-library");
        fs::rename(&lib, &original).unwrap();
        assert_eq!(call(&["checkout"])["code"], "private_runtime_integrity");
        let status = call(&["status"]);
        assert_eq!(status["data"]["control"]["owner"], "stopped");
        assert_eq!(status["data"]["loss"], "private_manager_lost");
        assert_eq!(call(&["checkout"])["status"], "refused");
        assert!(fs::read(file).unwrap().is_empty());
        fs::rename(original, lib).unwrap();
        assert_eq!(call(&["handback"])["status"], "verified");
    }
    assert_eq!(call(&["checkout"])["status"], "verified");
    drop(display::fixture_child(service, &wm));
    assert_eq!(call(&["save", reference])["code"], "observe_again");
    assert!(fs::read(file).unwrap().is_empty());
    let fresh = call(&["observe"]);
    assert_eq!(fresh["data"]["characters"], 10, "{fresh}");
    assert_eq!(
        call(&["save", fresh["data"]["ref"].as_str().unwrap()])["status"],
        "verified"
    );
    assert_eq!(fs::read(file).unwrap(), b"One effect\n");
}
