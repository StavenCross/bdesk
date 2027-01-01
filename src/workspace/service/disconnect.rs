//! Exercise real Unix socket shutdown in a disposable runtime.
use super::*;
use std::net::Shutdown;

fn request(name: &str) -> (UnixStream, UnixStream) {
    let (mut client, service) = UnixStream::pair().unwrap();
    let r = Request {
        #[cfg(feature = "diagnostics")]
        trace: None,
        session: Some(Session::new("codex", "Fixture", name).unwrap()),
        proof: String::new(),
        op: "checkout".into(),
        arg: String::new(),
        body: String::new(),
    };
    serde_json::to_writer(&mut client, &r).unwrap();
    client.write_all(b"\n").unwrap();
    (client, service)
}

#[test]
#[ignore = "needs the isolated private runtime"]
fn lost_checkout_before_start() {
    let mut server = Server::default();
    let (client, service) = request("gone");
    drop(client);
    assert_eq!(server.respond(service), Err(LOST));
    assert!(
        server.desktop.is_none(),
        "abandoned request started desktop"
    );
}

#[test]
#[ignore = "needs the isolated private runtime"]
fn lost_checkout_reply() {
    let mut server = Server::default();
    let (client, service) = request("first");
    // A live writer with a closed read end makes delivery fail after dispatch.
    client.shutdown(Shutdown::Read).unwrap();
    assert_eq!(server.respond(service), Err(LOST));
    assert!(server.desktop.is_some());
    let owner = || server.seat.get().unwrap().control.status(Instant::now())["owner"].clone();
    assert_eq!(owner(), "paused");

    let (next, service) = request("next");
    next.shutdown(Shutdown::Write).unwrap();
    server.respond(service).unwrap();
    let reply: Value = serde_json::from_slice(&read_line(&next).unwrap()).unwrap();
    assert_eq!(reply["status"], "verified");
    assert!(reply["data"].get("proof").is_none());

    // Losing a busy refusal cannot evict the legitimate owner.
    let (busy, service) = request("other");
    busy.shutdown(Shutdown::Read).unwrap();
    assert_eq!(server.respond(service), Err(LOST));
    assert_eq!(
        server.seat.get().unwrap().control.status(Instant::now())["owner"],
        "agent"
    );
}

#[test]
#[ignore = "requires private runtime and disposable KWrite"]
fn lost_checkout_edit_reply_keeps_unsaved_draft() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("draft.txt");
    let mut server = Server::default();
    let mut cmd = Request {
        #[cfg(feature = "diagnostics")]
        trace: None,
        session: Some(Session::new("codex", "Fixture", "edit").unwrap()),
        proof: String::new(),
        op: "checkout".into(),
        arg: String::new(),
        body: String::new(),
    };
    server.handle(&mut cmd).unwrap();
    cmd.op = "new".into();
    cmd.arg = file.to_str().unwrap().into();
    cmd.arg = server.handle(&mut cmd).unwrap()["ref"]
        .as_str()
        .unwrap()
        .into();
    cmd.op = "type".into();
    cmd.body = "draft".into();
    let (mut caller, service) = UnixStream::pair().unwrap();
    serde_json::to_writer(&mut caller, &cmd).unwrap();
    caller.write_all(b"\n").unwrap();
    caller.shutdown(Shutdown::Read).unwrap();
    assert_eq!(server.respond(service), Err(LOST));
    cmd.op = "observe".into();
    assert!(matches!(
        server.handle(&mut cmd),
        Err(("refused", "stale_checkout"))
    ));
    cmd.op = "checkout".into();
    server.handle(&mut cmd).unwrap();
    cmd.op = "observe".into();
    assert_eq!(server.handle(&mut cmd).unwrap()["characters"], 5);
    assert_eq!(fs::metadata(file).unwrap().len(), 0);
}

#[test]
#[ignore = "needs isolated private runtime"]
fn lost_checkout_delayed_reader() {
    let mut server = Server::default();
    let who = Session::new("codex", "Fixture", "delayed").unwrap();
    let path = directory(Target::Private).unwrap().join(&who.binding);
    let (first, service) = request("delayed");
    server.respond(service).unwrap();
    // Replacement succeeds before the first CLI even reads its reply.
    server.seat.operator("stop").unwrap();
    server.seat.operator("handback").unwrap();
    let (next, service) = request("delayed");
    server.respond(service).unwrap();
    for caller in [next, first] {
        let reply: Value = serde_json::from_slice(&read_line(&caller).unwrap()).unwrap();
        assert_eq!(reply["status"], "verified");
        assert!(
            reply["data"].get("proof").is_none(),
            "caller can overwrite a newer checkout"
        );
    }
    assert!(path.is_file());
}

#[test]
#[ignore = "needs isolated private runtime"]
fn lost_checkout_ticket_write() {
    let mut server = Server::default();
    let who = Session::new("codex", "Fixture", "blocked").unwrap();
    let path = directory(Target::Private).unwrap().join(&who.binding);
    fs::create_dir(&path).unwrap();
    let (client, service) = request("blocked");
    server.respond(service).unwrap();
    let reply: Value = serde_json::from_slice(&read_line(&client).unwrap()).unwrap();
    fs::remove_dir(path).unwrap();
    assert_eq!(reply["code"], "checkout_write_failed");
    assert_eq!(
        server.seat.get().unwrap().control.status(Instant::now())["owner"],
        "paused"
    );
}

#[test]
#[ignore = "requires private runtime and disposable KWrite"]
fn plan_after_handback_reports_change_before_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::default();
    let mut cmd = Request {
        #[cfg(feature = "diagnostics")]
        trace: None,
        session: Some(Session::new("codex", "Fixture", "plan").unwrap()),
        proof: String::new(),
        op: "checkout".into(),
        arg: String::new(),
        body: String::new(),
    };
    server.handle(&mut cmd).unwrap();
    cmd.op = "new".into();
    cmd.arg = dir.path().join("draft.txt").to_str().unwrap().into();
    server.handle(&mut cmd).unwrap();
    // Same boundary as a completed viewer return with its new checkout proof.
    server.seat.get().unwrap().refresh = true;
    cmd.op = "plan".into();
    cmd.arg = "editor".into();
    cmd.body =
        r#"[{"action":"type","role":"entry","text":"draft"},{"action":"read","role":"entry"}]"#
            .into();
    let stopped = server.handle(&mut cmd).unwrap();
    assert_eq!(stopped["reason"], "handoff");
    assert_eq!(stopped["completed"], 0);
    assert_eq!(stopped["handoff"]["change"], "unknown");
    cmd.op = "observe".into();
    assert_eq!(server.handle(&mut cmd).unwrap()["characters"], 0);
    cmd.op = "plan".into();
    assert_eq!(server.handle(&mut cmd).unwrap()["last"]["text"], "draft");
}

#[test]
#[ignore = "requires private runtime and disposable KWrite"]
fn lost_interrupted_plan_releases_only_its_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::default();
    let mut cmd = Request {
        #[cfg(feature = "diagnostics")]
        trace: None,
        session: Some(Session::new("codex", "Fixture", "partial").unwrap()),
        proof: String::new(),
        op: "checkout".into(),
        arg: String::new(),
        body: String::new(),
    };
    server.handle(&mut cmd).unwrap();
    cmd.op = "new".into();
    cmd.arg = dir.path().join("example.txt").to_str().unwrap().into();
    server.handle(&mut cmd).unwrap();
    cmd.op = "plan".into();
    cmd.arg = "editor".into();
    cmd.body=r#"[{"action":"type","role":"entry","text":"draft"},{"action":"press","name":"Nonexistent action"},{"action":"type","role":"entry","text":"wrong suffix"}]"#.into();
    let (mut caller, service) = UnixStream::pair().unwrap();
    serde_json::to_writer(&mut caller, &cmd).unwrap();
    caller.write_all(b"\n").unwrap();
    caller.shutdown(Shutdown::Read).unwrap();
    assert_eq!(server.respond(service), Err(LOST));
    cmd.op = "observe".into();
    assert_eq!(server.handle(&mut cmd), Err(("refused", "stale_checkout")));
    cmd.op = "checkout".into();
    server.handle(&mut cmd).unwrap();
    cmd.op = "observe".into();
    assert_eq!(server.handle(&mut cmd).unwrap()["characters"], 5);
}
