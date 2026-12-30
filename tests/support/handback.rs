//! Exercise a real edit in the authenticated private viewer, then return to CLI.
use serde_json::{Value, json};
use std::{
    io::{BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
};
pub fn cleared_draft(folder: &Path, run: impl Fn(&[&str], &str) -> Value) {
    let file = folder.join("handoff.txt");
    let mut viewer = BufReader::new(
        UnixStream::connect(
            folder
                .join(bdesk::package::PRIVATE)
                .join(bdesk::package::endpoint("view")),
        )
        .unwrap(),
    );
    let mut send = |msg: Value| {
        if msg == "Take" {
            super::frame::receive(&mut viewer);
        }
        let result = super::frame::send(&mut viewer, msg);
        assert_eq!(result["status"], "verified", "{result}");
    };
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    let open = run(&["new", file.to_str().unwrap()], "");
    let edit = run(&["type", open["data"]["ref"].as_str().unwrap()], "Original");
    let old = edit["data"]["ref"].as_str().unwrap();
    send(json!("Take"));
    // Ctrl+A, Backspace on the disposable Xvfb keymap.
    send(
        json!({"Input":[{"Key":[37,true]},{"Key":[38,true]},{"Key":[38,false]},{"Key":[37,false]},{"Key":[22,true]},{"Key":[22,false]}]}),
    );
    send(json!("Back"));
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    assert_eq!(run(&["save", old], "")["code"], "observe_again");
    let view = run(&["observe"], "");
    assert_eq!(view["data"]["characters"], 0);
    assert_eq!(view["data"]["handoff"]["change"], "unknown");
    let crop = run(
        &["crop", view["data"]["ref"].as_str().unwrap(), "0,0,80,40"],
        "",
    );
    assert_eq!(crop["status"], "verified");
    assert!(std::fs::read(&file).unwrap().is_empty());
    // Restore the text via Ctrl+Z, then hand back.
    send(json!("Take"));
    send(
        json!({"Input":[{"Key":[37,true]},{"Key":[52,true]},{"Key":[52,false]},{"Key":[37,false]}]}),
    );
    send(json!("Back"));
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    let fresh = run(&["observe"], "");
    assert_eq!(fresh["data"]["characters"], 8);
    let continued = run(
        &["append", fresh["data"]["ref"].as_str().unwrap()],
        " again",
    );
    assert_eq!(continued["status"], "verified", "{continued}");
    let saved = run(&["save", continued["data"]["ref"].as_str().unwrap()], "");
    assert_eq!(saved["status"], "verified", "{saved}");
    assert_eq!(std::fs::read(file).unwrap(), b"Original again\n");
    // A person can type and clear a new draft before the first agent edit.
    let blank = folder.join("cleared.txt");
    let opened = run(&["new", blank.to_str().unwrap()], "");
    assert_eq!(opened["status"], "verified", "{opened}");
    send(json!("Take"));
    send(
        json!({"Input":[{"Key":[38,true]},{"Key":[38,false]},{"Key":[22,true]},{"Key":[22,false]}]}),
    );
    send(json!("Back"));
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    let fresh = run(&["observe"], "");
    assert_eq!(fresh["data"]["characters"], 0);
    assert_eq!(fresh["data"]["handoff"]["change"], "unknown");
    // A stalled viewer sends no repeat events. The private X server must
    // not generate its own while it waits for the matching release.
    send(json!("Take"));
    send(json!({"Input":[{"Key":[38,true]}]}));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    send(json!({"Input":[{"Key":[38,false]}]}));
    send(json!("Back"));
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    assert_eq!(run(&["observe"], "")["data"]["characters"], 1);
    // Real repeat pairs received from the outer display still work.
    send(json!("Take"));
    for _ in 0..2 {
        send(json!({"Input":[{"Key":[38,true]},{"Key":[38,false]}]}));
    }
    send(json!("Back"));
    assert_eq!(run(&["checkout"], "")["status"], "verified");
    assert_eq!(run(&["observe"], "")["data"]["characters"], 3);
    assert!(std::fs::read(blank).unwrap().is_empty());
}

pub fn editor_crop(id: &str, folder: &Path, run: impl Fn(&[&str]) -> Value) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let observe = || {
        run(&["observe"])["data"]["ref"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let r = observe();
    let image = run(&["crop", &r, "0,0,160,64"]);
    assert_eq!(image["status"], "verified", "code={}", image["code"]);
    let check = |encoded: &Value| {
        let bytes = STANDARD.decode(encoded.as_str().unwrap()).unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().size(), (160, 64));
    };
    check(&image["data"]["png"]);
    assert_eq!(run(&["crop", &r, "0,0,160,64"])["code"], "observe_again");
    assert_eq!(
        run(&["crop", &observe(), "0,0,513,1"])["code"],
        "outside_observed_region"
    );
    let result = mcp(
        id,
        folder,
        "private_crop",
        json!({"ref":observe(),"region":"0,0,160,64"}),
    );
    let content = &result["result"]["content"][0];
    assert_eq!(content["type"], "image");
    assert_eq!(content["mimeType"], "image/png");
    check(&content["data"]);
}

// Only inspect existence and permission bits. The checkout proof stays private.
pub fn ticket(folder: &Path, id: &str, active: bool) {
    use std::os::unix::fs::MetadataExt;
    let who = bdesk::checkout::Session::new("hermes", "synthetic", id).unwrap();
    let path = folder.join(bdesk::package::PRIVATE).join(who.binding);
    if active {
        assert_eq!(path.metadata().unwrap().mode() & 0o077, 0);
    } else {
        assert!(!path.try_exists().unwrap(), "released proof retained");
    }
}

fn mcp(id: &str, folder: &Path, name: &str, arguments: Value) -> Value {
    use std::process::{Command, Stdio};
    let mut mcp = Command::new(super::BIN)
        .arg("mcp")
        .env("XDG_RUNTIME_DIR", folder)
        .env("HERMES_SESSION_ID", id)
        .env("HERMES_SESSION_PROFILE", "synthetic")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = mcp.stdin.take().unwrap();
    for msg in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}}),
    ] {
        writeln!(stream, "{msg}").unwrap();
    }
    drop(stream);
    let out = mcp.wait_with_output().unwrap();
    let result: Value = serde_json::from_str(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    result
}

// Both sessions leave an unsaved draft with an identical basename.
pub fn two_drafts(folder: &Path, run: impl Fn(&str, &[&str], &str) -> Value) {
    let sessions = [("first", "Alpha"), ("second", "Second draft")];
    let file = |id: &str| folder.join(id).join("same.txt");
    let ok = |id: &str, args: &[&str], text: &str| {
        let reply = run(id, args, text);
        assert_eq!(reply["status"], "verified", "{} {}", args[0], reply["code"]);
        reply["data"].clone()
    };
    for (id, text) in sessions {
        std::fs::create_dir(folder.join(id)).unwrap();
        ok(id, &["checkout"], "");
        assert_eq!(run(id, &["focus"], "")["code"], "no_draft");
        let new = ok(id, &["new", file(id).to_str().unwrap()], "");
        ok(id, &["type", new["ref"].as_str().unwrap()], text);
        ok(id, &["release"], "");
    }
    for (id, text) in sessions {
        ok(id, &["checkout"], "");
        assert_eq!(run(id, &["observe"], "")["code"], "focus_changed");
        if id == "first" {
            assert_eq!(run("second", &["focus"], "")["status"], "refused");
            ok(id, &["stop"], "");
            assert_eq!(run(id, &["focus"], "")["code"], "stopped");
            ok(id, &["handback"], "");
            ok(id, &["checkout"], "");
            assert_eq!(run(id, &["observe"], "")["code"], "focus_changed");
        }
        let focus = if id == "first" {
            ok(id, &["focus"], "")
        } else {
            let reply = mcp(id, folder, "private_focus", json!({}));
            let data: Value =
                serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            data["data"].clone()
        };
        assert_eq!(focus["focused"], true);
        assert_eq!(focus["observation_required"], true);
        let earlier = ok(id, &["observe"], "");
        ok(id, &["focus"], "");
        assert_eq!(
            run(id, &["save", earlier["ref"].as_str().unwrap()], "")["code"],
            "observe_again"
        );
        let view = ok(id, &["observe"], "");
        assert_eq!(view["characters"], text.len());
        ok(id, &["save", view["ref"].as_str().unwrap()], "");
        ok(id, &["release"], "");
        assert_eq!(
            std::fs::read_to_string(file(id)).unwrap(),
            format!("{text}\n")
        );
        if id == "first" {
            assert_eq!(std::fs::metadata(file("second")).unwrap().len(), 0);
        }
    }
}

// A local storage error must not hold the workspace until lease expiry.
pub fn failed_checkout(folder: &Path, run: impl Fn(&str, &[&str], &str) -> Value) {
    let who = bdesk::checkout::Session::new("hermes", "synthetic", "blocked").unwrap();
    let obstruction = folder.join(bdesk::package::PRIVATE).join(who.binding);
    std::fs::create_dir(&obstruction).unwrap();
    let failed = run("blocked", &["checkout"], "");
    std::fs::remove_dir(obstruction).unwrap();
    assert_eq!(failed["code"], "checkout_write_failed");
    assert_eq!(run("next", &["checkout"], "")["status"], "verified");
    assert_eq!(run("next", &["release"], "")["status"], "verified");
    ticket(folder, "next", false);
}
