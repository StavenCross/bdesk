use super::*;
use rustix::process::{Signal, pidfd_send_signal};

pub fn recover(
    service: &std::process::Child,
    file: &std::path::Path,
    reference: &str,
    call: impl Fn(&[&str]) -> Value,
) {
    let registry = std::path::Path::new("/usr/libexec/at-spi2-registryd");
    pidfd_send_signal(display::fixture_child(service, registry), Signal::KILL).unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    let status = loop {
        let status = call(&["status"]);
        if status["data"]["loss"] == "private_registry_lost" {
            break status;
        }
        assert!(Instant::now() < until, "registry loss missing");
        thread::sleep(Duration::from_millis(15));
    };
    let stale = call(&["save", reference]);
    assert_eq!(status["data"]["control"]["owner"], "stopped");
    assert_eq!(stale["status"], "refused");
    assert_eq!(call(&["handback"])["status"], "verified");
    assert_eq!(call(&["checkout"])["status"], "verified");
    assert_eq!(call(&["save", reference])["code"], "observe_again");
    assert!(fs::read(file).unwrap().is_empty());
    let fresh = call(&["observe"]);
    assert_eq!(fresh["data"]["characters"], 10, "{}", fresh["code"]);
    assert_eq!(
        call(&["save", fresh["data"]["ref"].as_str().unwrap()])["status"],
        "verified"
    );
    assert_eq!(fs::read(file).unwrap(), b"One effect\n");
    let clean = call(&["observe"]);
    assert_eq!(
        call(&["close", clean["data"]["ref"].as_str().unwrap()])["status"],
        "verified"
    );
    assert_eq!(call(&["reopen"])["status"], "verified");
    drop(display::fixture_child(service, registry));
}
