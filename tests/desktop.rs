#[path = "support/display.rs"]
mod display;
#[path = "support/foreground.rs"]
mod foreground;
#[path = "support/independence.rs"]
mod independence;
#[path = "support/note.rs"]
mod note;
use note::{Client, note};
#[path = "support/focus.rs"]
mod focus;
mod support;
use serde_json::Value;
use std::process::Command;

#[test]
fn personal_probe_distinguishes_missing_session_from_usable_desktop() {
    let out = Command::new(env!("CARGO_BIN_EXE_bdesk"))
        .args(["personal", "probe"])
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/bdesk-session",
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["code"], "session_unavailable");
    assert!(out.stderr.is_empty());
}

#[test]
fn missing_private_runtime_never_uses_personal_display() {
    let empty = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bdesk"))
        .args(["private", "check"])
        .env("BDESK_TEST_PREFIX", empty.path())
        .env("DISPLAY", ":0")
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(result["code"], "private_runtime_missing");
}

#[test]
#[ignore = "requires authorized personal desktop launches and a paired browser"]
fn personal_editor() {
    editor(false)
}
#[test]
#[ignore = "requires awake display and authorized personal qualification"]
fn personal_foreground() {
    assert_eq!(
        std::env::var("BDESK_DIRECTED_TEST").as_deref(),
        Ok("disposable")
    );
    editor(true)
}
fn editor(directed: bool) {
    use std::{
        io::Write,
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };
    assert_eq!(
        std::env::var("BDESK_PERSONAL_TEST").as_deref(),
        Ok("disposable")
    );
    let bin = support::BIN;
    let id = bdesk::checkout::nonce().unwrap();
    let folder = tempfile::Builder::new()
        .prefix("bdesk-demo-")
        .tempdir_in(std::env::var_os("XDG_RUNTIME_DIR").unwrap())
        .unwrap()
        .keep();
    let file = folder.join(format!("note-{}.txt", &id[..12]));
    let runtime = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap());
    let client = Client::notes(&id, &runtime);
    eprintln!("personal_transport={}", client.transport());
    let run = |args: &[&str], input: &str| client.run(args, input);
    let ok = |args: &[&str], input: &str| client.ok(args, input);
    let start = Instant::now();
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut server = Server(
        Command::new(bin)
            .args(["personal", "serve"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    thread::sleep(Duration::from_millis(120));
    assert!(server.0.try_wait().unwrap().is_none());
    ok(&["personal", "checkout"], "");
    let opened = ok(
        &[
            "personal",
            if directed { "new-x11" } else { "new" },
            file.to_str().unwrap(),
        ],
        "",
    );
    let first = opened["ref"].as_str().unwrap();
    eprintln!(
        "first_desktop_ms={} observation_bytes={}",
        start.elapsed().as_millis(),
        opened.to_string().len()
    );
    client.interrupt("personal", first);
    ok(&["personal", "observe"], "");
    let ((fact, private), focused, count) = focus::during(server.0.id(), || {
        let opened = ok(&["browser", "open"], "https://example.com/");
        let task = opened["ref"].as_str().unwrap();
        let fact = ok(&["browser", "observe", task], "");
        let body = run(&["browser", "read", task, "start"], "");
        ok(&["browser", "close", task], "");
        assert_eq!(body["data"]["model_images"], 0);
        let purpose = body["data"]["text"]
            .as_str()
            .unwrap()
            .split(|c: char| !c.is_alphabetic())
            .find(|word| *word == "documentation")
            .unwrap();
        assert!(fact["title"] == "Example Domain" && fact["links"][0] == "Learn more");
        let fact = format!("{} — {purpose}", fact["title"].as_str().unwrap());
        let mut child = Command::new("/usr/bin/systemd-run")
            .args([
                "--user",
                "--quiet",
                "--collect",
                "--wait",
                "--pipe",
                "-p",
                "RuntimeMaxSec=20",
                "-p",
                "LimitCORE=0",
                "-p",
                "CPUQuota=200%",
                "-p",
                "MemoryMax=2G",
                "--working-directory=/",
                "--setenv=BDESK_TEST_PREFIX",
            ])
            .arg(format!(
                "--setenv=BDESK_NOTE_TRANSPORT={}",
                client.transport()
            ))
            .args(["-p", "RuntimeDirectoryMode=0700", "-p"])
            .arg(format!("RuntimeDirectory=bdesk-note-{}", &id[..10]))
            .arg(std::env::current_exe().unwrap())
            .args(["private_note", "--exact", "--ignored", "--nocapture"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(fact.as_bytes())
            .unwrap();
        let private = child.wait_with_output().unwrap();
        (fact, private)
    });
    if directed {
        foreground::directed(&file, &fact, &client)
    } else {
        note("personal", &file, &fact, ok);
    }
    eprintln!(
        "personal_and_browser_calls={} reply_bytes={}",
        client.calls.get(),
        client.bytes.get()
    );
    eprintln!("integrated_ms={}", start.elapsed().as_millis());
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(folder).unwrap();
    eprintln!(
        "active_samples={count} preserved={focused} private_ok={}",
        private.status.success()
    );
    assert!(focused && count > 10);
    assert!(private.status.success());
    assert!(
        String::from_utf8(private.stdout)
            .unwrap()
            .contains("test private_note ... ok")
    );
}

#[test]
fn personal_screen_check_needs_a_checkout_context() {
    let root = tempfile::tempdir().unwrap();
    let reply = Command::new(env!("CARGO_BIN_EXE_bdesk"))
        .args(["personal", "screen-check"])
        .env_clear()
        .env("XDG_RUNTIME_DIR", root.path())
        .output()
        .unwrap();
    let body: Value = serde_json::from_slice(&reply.stdout).unwrap();
    assert_eq!(body["code"], "session_required");
}

#[test]
#[ignore = "only as the disposable child of personal_editor"]
fn private_note() {
    use std::{
        io::Read,
        process::Stdio,
        time::{Duration, Instant},
    };
    let root = std::path::PathBuf::from(std::env::var_os("RUNTIME_DIRECTORY").unwrap());
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("bdesk-note-")
    );
    let mut fact = String::new();
    std::io::stdin()
        .take(128)
        .read_to_string(&mut fact)
        .unwrap();
    assert!(fact == "Example Domain — documentation");
    let file = root.join("private.txt");
    let id = bdesk::checkout::nonce().unwrap();
    let bin = support::BIN;
    let mut server = Command::new(bin)
        .args(["private", "serve"])
        .env("XDG_RUNTIME_DIR", &root)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let client = Client::notes(&id, &root);
    eprintln!("private_transport={}", client.transport());
    let ok = |args: &[&str], input: &str| client.ok(args, input);
    let start = Instant::now();
    while !root
        .join(bdesk::package::PRIVATE)
        .join(bdesk::package::endpoint("control"))
        .exists()
    {
        assert!(server.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(15));
    }
    ok(&["private", "checkout"], "");
    let opened = ok(&["private", "new", file.to_str().unwrap()], "");
    client.interrupt("private", opened["ref"].as_str().unwrap());
    note("private", &file, &fact, ok);
    eprintln!(
        "private_ms={} calls={} reply_bytes={}",
        start.elapsed().as_millis(),
        client.calls.get(),
        client.bytes.get()
    );
    // Lose only this test's private display before the personal save.
    display::end_fixture_display(&server);
    let deadline = Instant::now() + Duration::from_secs(3);
    while ok(&["private", "status"], "")["loss"] != "private_display_lost" {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        "Example Domain — documentation\nRésumé ✓🚀\n"
    );
    server.kill().unwrap();
    server.wait().unwrap();
}
