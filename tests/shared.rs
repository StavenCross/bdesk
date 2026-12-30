//! Run manually inside a disposable systemd scope. Two callers share a profile.
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
#[path = "support/frame.rs"]
mod frame;
#[path = "support/handback.rs"]
mod handback;
mod support;
use support::BIN;

#[test]
#[ignore = "requires signed staged desktop components"]
fn exclusive_and_persistent() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    let run = |id: &str, args: &[&str], text: &str| {
        let mut child = Command::new(BIN)
            .arg("private")
            .args(args)
            .env("XDG_RUNTIME_DIR", folder)
            .env("HERMES_SESSION_ID", id)
            .env("HERMES_PROFILE_NAME", "launcher")
            .env("HERMES_SESSION_PROFILE", "synthetic")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        let reply = child.wait_with_output().unwrap();
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()
    };
    let mut service = Command::new(BIN)
        .args(["private", "serve"])
        .env("XDG_RUNTIME_DIR", folder)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(service.try_wait().unwrap().is_none(), "service exited");
        if run("a", &["status"], "")["status"] == "verified" {
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(25));
    }
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| run("a", &["checkout"], ""));
        let b = s.spawn(|| run("b", &["checkout"], ""));
        (a.join().unwrap(), b.join().unwrap())
    });
    let (id, other, winner, loser) = if a["status"] == "verified" {
        ("a", "b", a, b)
    } else {
        ("b", "a", b, a)
    };
    assert_eq!(winner["status"], "verified", "{winner}");
    assert!(
        winner["data"]["control"]["label"]
            .as_str()
            .unwrap()
            .starts_with("synthetic · ")
    );
    assert_eq!(loser["code"], "busy", "{loser}");
    let duplicate = run(id, &["checkout"], "");
    assert_eq!(duplicate["code"], "already_checked_out");
    assert!(
        duplicate["recovery"]["next"]
            .as_str()
            .unwrap()
            .contains("existing checkout")
    );
    assert_ne!(run(other, &["release"], "")["status"], "verified");
    handback::ticket(folder, id, true);
    let file = folder.join("output.txt");
    let opened = run(id, &["new", file.to_str().unwrap()], "");
    let reference = opened["data"]["ref"]
        .as_str()
        .expect("document observation");
    let motion = run(id, &["point", reference, "21,32"], "");
    assert_eq!(motion["status"], "verified", "{motion}");
    {
        use std::io::BufReader;
        let socket = std::os::unix::net::UnixStream::connect(
            folder
                .join(bdesk::package::PRIVATE)
                .join(bdesk::package::endpoint("view")),
        )
        .unwrap();
        let status = frame::receive(&mut BufReader::new(socket));
        assert_eq!(status["data"]["pointer"], motion["data"]);
    }
    let refreshed = run(id, &["observe"], "");
    let reference = refreshed["data"]["ref"].as_str().unwrap();
    // A separate protocol process for the same session must see the CLI checkout.
    let mut mcp = Command::new(BIN)
        .args(["mcp", "--compact"])
        .env("XDG_RUNTIME_DIR", folder)
        .env("HERMES_SESSION_ID", id)
        .env("HERMES_PROFILE_NAME", "other-launcher")
        .env("HERMES_SESSION_PROFILE", "synthetic")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = mcp.stdin.take().unwrap();
    for msg in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"private_desktop","arguments":{"action":"type","ref":reference,"text":"Synthetic note 42"}}}),
    ] {
        writeln!(stream, "{msg}").unwrap();
    }
    drop(stream);
    let reply = mcp.wait_with_output().unwrap();
    assert!(reply.status.success());
    let response: Value = serde_json::from_str(
        String::from_utf8(reply.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    let typed: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(typed["status"], "verified", "{typed}");
    assert_ne!(run(id, &["type", reference], "Wrong")["status"], "verified");
    handback::editor_crop(id, folder, |args| run(id, args, ""));
    let fresh_before_stop = run(id, &["observe"], "");
    let old = fresh_before_stop["data"]["ref"].as_str().unwrap();
    assert!(std::fs::read(&file).unwrap().is_empty());
    // Stall a real command connection before its newline. Operator traffic must
    // continue without waiting for the one-second request timeout.
    let mut stalled = std::os::unix::net::UnixStream::connect(
        folder
            .join(bdesk::package::PRIVATE)
            .join(bdesk::package::endpoint("control")),
    )
    .unwrap();
    stalled.write_all(b"{").unwrap();
    thread::sleep(Duration::from_millis(30));
    let start = Instant::now();
    let paused = run(id, &["stop"], "");
    let elapsed = start.elapsed();
    drop(stalled);
    eprintln!("stop_ms={}", elapsed.as_millis());
    assert!(elapsed < Duration::from_millis(500));
    assert_eq!(paused["data"]["control"]["owner"], "stopped", "{paused}");
    assert_ne!(run(id, &["save", old], "")["status"], "verified");
    assert_ne!(run(other, &["checkout"], "")["status"], "verified");
    assert_eq!(run(id, &["handback"], "")["status"], "verified");
    assert_eq!(run(id, &["checkout"], "")["status"], "verified");
    assert_ne!(run(id, &["save", old], "")["status"], "verified");
    assert_eq!(run(id, &["release"], "")["status"], "verified");
    handback::ticket(folder, id, false);
    assert_eq!(run(other, &["checkout"], "")["status"], "verified");
    assert_ne!(run(other, &["save", old], "")["status"], "verified");
    assert_eq!(run(other, &["release"], "")["status"], "verified");
    assert_eq!(run(id, &["checkout"], "")["status"], "verified");
    assert_ne!(run(id, &["save", old], "")["status"], "verified");
    let view = run(id, &["observe"], "");
    assert_eq!(view["data"]["characters"], 17, "{view}");
    let preserved = folder.join("original.txt");
    let saved = run(id, &["save", view["data"]["ref"].as_str().unwrap()], "");
    assert_eq!(saved["status"], "verified", "{saved}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Synthetic note 42\n"
    );
    let close = |v: &Value| run(id, &["close", v["data"]["ref"].as_str().unwrap()], "");
    let closed = close(&run(id, &["observe"], ""));
    assert_eq!(closed["data"]["closed"], true, "{closed}");
    let reopened = run(id, &["reopen"], "");
    assert_eq!(reopened["status"], "verified", "{reopened}");
    let first = reopened["data"]["ref"].as_str().unwrap();
    let bad = run(id, &["append", first], "\0");
    assert_eq!(bad["code"], "invalid_text");
    let refreshed = run(id, &["observe"], "");
    let first = refreshed["data"]["ref"].as_str().unwrap();
    let edited = run(id, &["append", first], "Résumé");
    assert_eq!(edited["status"], "verified", "{edited}");
    assert_eq!(
        run(id, &["append", first], "duplicate")["code"],
        "stale_observation"
    );
    let dirty = run(id, &["observe"], "");
    assert_eq!(close(&dirty)["code"], "unsaved_changes");
    let fresh = run(id, &["observe"], "");
    let more = run(
        id,
        &["append", fresh["data"]["ref"].as_str().unwrap()],
        " ✓🚀",
    );
    assert_eq!(more["status"], "verified", "{more}");
    let result = run(id, &["save", more["data"]["ref"].as_str().unwrap()], "");
    assert_eq!(result["status"], "verified", "{result}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Synthetic note 42\nRésumé ✓🚀\n"
    );
    let clean = run(id, &["observe"], "");
    let again = run(
        id,
        &["append", clean["data"]["ref"].as_str().unwrap()],
        "Final",
    );
    assert_eq!(again["status"], "verified", "{again}");
    let result = run(id, &["save", again["data"]["ref"].as_str().unwrap()], "");
    assert_eq!(result["status"], "verified", "{result}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "Synthetic note 42\nRésumé ✓🚀\nFinal\n"
    );
    assert_eq!(close(&run(id, &["observe"], ""))["data"]["closed"], true);
    std::fs::rename(&file, &preserved).unwrap();
    std::fs::copy(&preserved, &file).unwrap();
    assert_eq!(run(id, &["reopen"], "")["status"], "verified");
    assert_eq!(close(&run(id, &["observe"], ""))["data"]["closed"], true);
    assert_eq!(run(id, &["release"], "")["status"], "verified");
    test_takeover(folder);
    handback::cleared_draft(folder, |args, text| run(id, args, text));
    assert_eq!(run(id, &["release"], "")["status"], "verified");
    handback::two_drafts(folder, run);
    handback::failed_checkout(folder, run);
    // Terminate this disposable fixture only. The enclosing test unit owns descendants.
    service.kill().unwrap();
    service.wait().unwrap();
}

fn test_takeover(folder: &std::path::Path) {
    use std::io::BufReader;
    let connect = || {
        std::os::unix::net::UnixStream::connect(
            folder
                .join(bdesk::package::PRIVATE)
                .join(bdesk::package::endpoint("view")),
        )
        .unwrap()
    };
    let mut viewer = BufReader::new(connect());
    use frame::send;
    frame::receive(&mut viewer);
    let take = send(&mut viewer, json!("Take"));
    assert_eq!(take["data"]["control"]["owner"], "human", "{take}");
    let input = json!({"Input":[{"Key":[50,true]}]});
    assert_eq!(
        send(&mut BufReader::new(connect()), input.clone())["status"],
        "refused"
    );
    assert_eq!(send(&mut viewer, input)["status"], "verified");
    drop(viewer);
    let mut observer = BufReader::new(connect());
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let s = send(&mut observer, json!("Status"));
        if s["data"]["control"]["owner"] == "stopped" && s["data"]["in_flight"].is_null() {
            break;
        }
        assert!(Instant::now() < until, "{s}");
    }
    assert_eq!(
        send(&mut observer, json!("Take"))["code"],
        "viewer_frame_required"
    );
    frame::receive(&mut observer);
    assert_eq!(send(&mut observer, json!("Take"))["status"], "verified");
    let state = send(&mut observer, json!("Status"));
    assert_eq!(state["data"]["held"], 0, "{state}");
    assert_eq!(send(&mut observer, json!("Back"))["status"], "verified");
}
