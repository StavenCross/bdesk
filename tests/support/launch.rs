use super::*;
use rustix::process::{Signal, pidfd_send_signal};
use serde_json::json;
use std::path::Path;

pub fn during_start(
    service: &std::process::Child,
    dir: &Path,
    file: &Path,
    cmd: impl Fn(&[&str]) -> Command,
    call: impl Fn(&[&str]) -> Value,
) {
    let mut viewer =
        BufReader::new(UnixStream::connect(dir.join(bdesk::package::endpoint("view"))).unwrap());
    frame::receive(&mut viewer);
    assert_eq!(call(&["release"])["status"], "verified");
    let other = |args: &[&str]| {
        let mut c = cmd(args);
        c.env("HERMES_SESSION_ID", "next");
        c
    };
    assert!(other(&["checkout"]).output().unwrap().status.success());
    let bus = display::fixture_child(service, Path::new("/usr/bin/dbus-daemon"));
    pidfd_send_signal(&bus, Signal::STOP).unwrap();
    let (done, resume) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        let _ = resume.recv_timeout(Duration::from_millis(1500));
        pidfd_send_signal(bus, Signal::CONT).unwrap();
    });
    let second = file.with_file_name("next.txt");
    let mut launch = other(&["new", second.to_str().unwrap()])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while !second.exists() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(100));
    assert!(launch.try_wait().unwrap().is_none());
    let take = frame::send(&mut viewer, json!("Take"));
    let input = frame::send(
        &mut viewer,
        json!({"Input":[{"Key":[38,true]},{"Key":[38,false]}]}),
    );
    let back = frame::send(&mut viewer, json!("Back"));
    done.send(()).unwrap();
    watchdog.join().unwrap();
    let opened = launch.wait_with_output().unwrap();
    assert_eq!(take["data"]["control"]["owner"], "human");
    assert_eq!(take["data"]["in_flight"], "new");
    assert_eq!(input["code"], "in_flight");
    assert_eq!(back["code"], "in_flight");
    assert!(opened.status.success());
    let fresh = frame::receive(&mut viewer);
    assert_eq!(fresh["data"]["mine"], true);
    assert!(fresh["data"]["in_flight"].is_null());
    assert_eq!(
        frame::send(&mut viewer, json!("Back"))["status"],
        "verified"
    );
    assert_eq!(call(&["checkout"])["status"], "verified");
    assert_eq!(call(&["focus"])["status"], "verified");
    let seen = call(&["observe"]);
    assert_eq!(seen["data"]["characters"], 10);
    let save = call(&["save", seen["data"]["ref"].as_str().unwrap()]);
    assert_eq!(save["status"], "verified");
    assert_eq!(fs::read(file).unwrap(), b"One effect\n");
    assert!(fs::read(second).unwrap().is_empty());
}
