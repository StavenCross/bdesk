//! Relay one request, then lose the reply. Observe the saved file independently.
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[path = "support/display.rs"]
mod display;
#[path = "support/frame.rs"]
mod frame;
#[path = "support/manager.rs"]
mod manager;
mod support;
use support::BIN;

#[path = "support/interruptions.rs"]
mod interruptions;
#[path = "support/launch.rs"]
mod launch;
#[path = "support/registry.rs"]
mod registry;
enum Failure {
    Launch,
    Registry,
    Manager,
    Frozen,
    Held,
    LostReply,
    ClientCrash,
    Display,
}
fn exercise(failure: Failure) {
    let crash = matches!(failure, Failure::ClientCrash);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let dir = root.join(bdesk::package::PRIVATE);
    let file = root.join("fixture.txt");
    let bin = if matches!(failure, Failure::Manager) && bdesk::package::PACKAGED {
        manager::copy_package(root)
    } else {
        BIN.into()
    };
    let cmd = |args: &[&str]| {
        let mut c = Command::new(&bin);
        c.arg("private")
            .args(args)
            .env("XDG_RUNTIME_DIR", root)
            .env("HERMES_SESSION_ID", "fixture")
            .env("HERMES_PROFILE_NAME", "Lab");
        c
    };
    let call = |args: &[&str]| {
        serde_json::from_slice::<Value>(&cmd(args).output().unwrap().stdout).unwrap()
    };
    let start = || {
        let mut s = cmd(&["serve"]).stdout(Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while call(&["status"])["status"] != "verified" {
            assert!(s.try_wait().unwrap().is_none() && Instant::now() < until);
            thread::sleep(Duration::from_millis(15));
        }
        s
    };
    let mut service = start();
    assert_eq!(call(&["checkout"])["status"], "verified");
    let open = call(&["new", file.to_str().unwrap()]);
    let mut child = cmd(&["type", open["data"]["ref"].as_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"One effect")
        .unwrap();
    let edit: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    let reference = edit["data"]["ref"].as_str().unwrap();
    if matches!(
        failure,
        Failure::Manager | Failure::Registry | Failure::Launch
    ) {
        if matches!(failure, Failure::Launch) {
            launch::during_start(&service, &dir, &file, cmd, call);
        } else if matches!(failure, Failure::Registry) {
            registry::recover(&service, &file, reference, call);
        } else {
            manager::recover(&service, &file, reference, call);
        }
        service.kill().unwrap();
        service.wait().unwrap();
        return;
    }
    if matches!(failure, Failure::Display | Failure::Held | Failure::Frozen) {
        use serde_json::json;
        let mut viewer = BufReader::new(
            UnixStream::connect(dir.join(bdesk::package::endpoint("view"))).unwrap(),
        );
        frame::receive(&mut viewer);
        let mut send = |command: Value| frame::send(&mut viewer, command);
        let held = json!({"Input":[{"Key":[50,true]}]});
        if matches!(failure, Failure::Held | Failure::Frozen) {
            assert_eq!(send(json!("Take"))["data"]["control"]["owner"], "human");
            assert_eq!(send(held.clone())["status"], "verified");
            assert_eq!(send(json!("Status"))["data"]["held"], 1);
        }
        if matches!(failure, Failure::Frozen) {
            use rustix::process::{Signal, pidfd_send_signal};
            let fd = display::fixture_display(&service);
            pidfd_send_signal(&fd, Signal::STOP).unwrap();
            let (done, resume) = std::sync::mpsc::channel::<()>();
            let watchdog = thread::spawn(move || {
                let _ = resume.recv_timeout(Duration::from_millis(1400));
                pidfd_send_signal(fd, Signal::CONT).unwrap();
            });
            let start = Instant::now();
            let stop = call(&["stop"]);
            let elapsed = start.elapsed();
            let status = call(&["status"]);
            let blocked = call(&["handback"]);
            let _ = done.send(());
            watchdog.join().unwrap();
            eprintln!("cli_freeze_stop_ms={}", elapsed.as_millis());
            assert!(elapsed < Duration::from_millis(400));
            for result in [stop, status] {
                assert_eq!(result["data"]["control"]["owner"], "stopped");
                assert_eq!(result["data"]["in_flight"], "viewer-release");
            }
            assert_eq!(blocked["code"], "in_flight");
            let until = Instant::now() + Duration::from_secs(2);
            while !call(&["status"])["data"]["in_flight"].is_null() {
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(send(held)["status"], "refused");
            assert_eq!(call(&["handback"])["status"], "verified");
            assert_eq!(call(&["checkout"])["status"], "verified");
            assert_eq!(call(&["save", reference])["code"], "observe_again");
            assert!(fs::read(&file).unwrap().is_empty());
            assert_eq!(call(&["observe"])["status"], "verified");
            service.kill().unwrap();
            service.wait().unwrap();
            return;
        }
        display::end_fixture_display(&service);
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let status = call(&["status"]);
            if status["data"]["loss"] == "private_display_lost" {
                assert_eq!(status["data"]["control"]["owner"], "stopped");
                assert_eq!(status["data"]["running"], false);
                break;
            }
            assert!(Instant::now() < until, "display death went unreported");
            thread::sleep(Duration::from_millis(30));
        }
        let empty = send(json!("Frame"));
        assert_eq!(empty["data"]["loss"], "private_display_lost");
        assert_eq!(empty["data"]["held"], 0);
        assert_eq!(empty["data"]["mine"], false);
        assert!(empty["data"]["bytes"].is_null());
        assert_eq!(call(&["save", reference])["status"], "refused");
        assert_eq!(call(&["checkout"])["status"], "refused");
        assert_eq!(call(&["handback"])["status"], "verified");
        assert_eq!(call(&["checkout"])["status"], "verified");
        assert_eq!(call(&["save", reference])["code"], "observe_again");
        assert_eq!(call(&["observe"])["code"], "no_draft");
        assert_eq!(send(held)["status"], "refused");
        let fresh = send(json!("Status"));
        assert!(fresh["data"]["loss"].is_null());
        assert_eq!(fresh["data"]["running"], true);
        assert_eq!(send(json!("Take"))["code"], "viewer_frame_required");
        assert_eq!(call(&["status"])["data"]["control"]["owner"], "agent");
        assert!(fs::read(&file).unwrap().is_empty());
        let replacement = root.join("after.txt");
        assert_eq!(
            call(&["new", replacement.to_str().unwrap()])["data"]["characters"],
            0
        );
        assert_eq!(call(&["release"])["status"], "verified");
        assert_eq!(send(json!("Frame"))["data"]["bytes"], 1920 * 1080 * 4);
        assert_eq!(send(json!("Take"))["status"], "verified");
        assert_eq!(send(json!("Back"))["status"], "verified");
        service.kill().unwrap();
        service.wait().unwrap();
        return;
    }
    let original = dir.join("original");
    let control = dir.join(bdesk::package::endpoint("control"));
    fs::rename(&control, &original).unwrap();
    let relay = UnixListener::bind(&control).unwrap();
    let mut save = cmd(&["save", reference])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (client, _) = relay.accept().unwrap();
    let mut request = Vec::new();
    BufReader::new(&client)
        .read_until(b'\n', &mut request)
        .unwrap();
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
    let changes = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).unwrap();
    inotify::add_watch(&changes, root, WatchFlags::MOVED_TO | WatchFlags::MODIFY).unwrap();
    let mut server = UnixStream::connect(&original).unwrap();
    server.write_all(&request).unwrap();
    let mut response = Vec::new();
    BufReader::new(&server)
        .read_until(b'\n', &mut response)
        .unwrap();
    let reply: Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(
        reply["status"], "verified",
        "service code {}",
        reply["code"]
    );
    assert_eq!(fs::read(&file).unwrap(), b"One effect\n");
    if crash {
        // The client disappears while the relay still holds its reply.
        save.kill().unwrap();
    }
    drop(client);
    let output = save.wait_with_output().unwrap();
    if !crash {
        let lost: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(lost["status"], "unknown");
    }
    relay.set_nonblocking(true).unwrap();
    assert!(relay.accept().is_err());
    fs::rename(&original, &control).unwrap();
    if !crash {
        let observed = call(&["observe"]);
        assert_eq!(observed["status"], "verified");
        assert_eq!(fs::read(&file).unwrap(), b"One effect\n");
    }
    // Crash only our disposable service and verify a stale proof cannot be reused.
    service.kill().unwrap();
    service.wait().unwrap();
    let mut restarted = start();
    assert_eq!(call(&["save", reference])["code"], "stale_checkout");
    assert_eq!(fs::read(&file).unwrap(), b"One effect\n");
    assert_eq!(call(&["checkout"])["status"], "verified");
    assert_eq!(call(&["save", reference])["code"], "observe_again");
    assert_eq!(
        call(&["new", file.to_str().unwrap()])["code"],
        "new_file_unavailable"
    );
    assert_eq!(fs::read(&file).unwrap(), b"One effect\n");
    restarted.kill().unwrap();
    restarted.wait().unwrap();
    let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(changes, &mut buf);
    let mut writes = 0;
    loop {
        match reader.next() {
            Ok(e) => {
                assert!(!e.events().contains(inotify::ReadFlags::QUEUE_OVERFLOW));
                if e.file_name() == Some(c"fixture.txt") {
                    writes += 1
                }
            }
            Err(rustix::io::Errno::AGAIN) => break,
            Err(e) => panic!("watch failed {e}"),
        }
    }
    assert_eq!(writes, 1);
}
