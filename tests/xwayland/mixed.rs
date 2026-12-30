use super::*;
use std::io::Write;

// A short-lived MCP process must use the same lease and references as the CLI.
fn mcp(name: &str, arguments: Value) -> Value {
    use serde_json::json;
    let mut child = cmd("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for msg in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}}),
    ] {
        writeln!(input, "{msg}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let reply: Value = serde_json::from_str(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reply["id"], 2);
    let result = &reply["result"];
    let body: Value =
        serde_json::from_str(result["content"][0]["text"].as_str().expect(name)).unwrap();
    assert_eq!(result["isError"], body["status"] != "verified");
    body
}

pub(super) fn mixed_workflow() {
    use serde_json::json;
    let path = env::current_dir().unwrap().join("mixed.txt");
    let open = mcp("personal_new_x11", json!({"path":path}));
    assert_eq!(open["data"]["directed"], true);
    let typed = ok(&["type", reference(&open["data"])], "Example 🦀 Domain");
    let drag = mcp(
        "personal_drag",
        json!({"ref":reference(&typed),"range":"10,8:75,8"}),
    );
    assert!(drag["data"]["selection"].is_array());
    let click = mcp(
        "personal_click",
        json!({"ref":reference(&drag["data"]),"offset":"220,8"}),
    );
    assert_eq!(click["status"], "verified");
    let args = json!({"ref":reference(&click["data"]),"letter":"q"});
    support::personal_stop(env::var_os("XDG_RUNTIME_DIR").unwrap());
    assert_eq!(mcp("personal_key", args.clone())["code"], "stopped");
    ok(&["handback"], "");
    ok(&["checkout"], "");
    assert_eq!(mcp("personal_key", args)["code"], "observe_again");
    let obs = ok(&["observe"], "");
    let key = mcp("personal_key", json!({"ref":reference(&obs),"letter":"q"}));
    assert_eq!(key["status"], "verified", "key code={}", key["code"]);
    ok(&["save", reference(&key["data"])], "");
    assert_eq!(fs::read(path).unwrap(), "Example 🦀 Domainq\n".as_bytes());
    let saved = ok(&["observe"], "");
    ok(&["close", reference(&saved)], "");
    eprintln!("guest mixed MCP and CLI verified");
}

pub(super) fn full_note() {
    let path = env::current_dir().unwrap().join("full.txt");
    let open = ok(&["new-x11", path.to_str().unwrap()], "");
    let text = "é".repeat(32_768);
    let typed = ok(&["type", reference(&open)], &text);
    let key = mcp(
        "personal_key",
        serde_json::json!({"ref":reference(&typed),"letter":"q"}),
    );
    assert_eq!(key["code"], "invalid_text", "key result {}", key["status"]);
    let unchanged = ok(&["observe"], "");
    ok(&["save", reference(&unchanged)], "");
    assert!(fs::read(path).unwrap() == format!("{text}\n").as_bytes());
    let saved = ok(&["observe"], "");
    ok(&["close", reference(&saved)], "");
    eprintln!("guest full note preserved");
}

// Independent of Bdesk's child list, like an already open personal app.
pub(super) fn existing_apps() {
    use serde_json::json;
    let launch = |name: &str| {
        let mut child = Command::new("/usr/bin/yad")
            .args([
                "--entry",
                "--title",
                name,
                "--entry-text=Initial",
                "--button=Finish:0",
            ])
            .env("GDK_BACKEND", "x11")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let window = wait(|| {
            assert!(child.try_wait().unwrap().is_none());
            let matches = ok(&["app", "find", name], "");
            matches["windows"][0]["ref"].as_str().map(str::to_owned)
        });
        (child, window)
    };
    let entry = |window: &str| {
        let result = ok(&["app", "wait", window, "entry"], "");
        assert_eq!(result["controls"].as_array().unwrap().len(), 1);
        reference(&result["controls"][0]).to_owned()
    };
    let (mut first, a) = launch("FixtureOne");
    let stale = entry(&a);
    let (second, b) = launch("FixtureTwo");
    assert_ne!(a, b);
    // Model an existing personal application minimized behind another window.
    assert!(
        Command::new("/usr/bin/xdotool")
            .args([
                "search",
                "--onlyvisible",
                "--name",
                "^FixtureOne$",
                "windowminimize",
                "--sync"
            ])
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(call(&["type", &stale], "Wrong")["code"], "stale_control");
    assert_eq!(
        call(&["app", "controls", &a], "")["code"],
        "application_not_focused"
    );
    let found = mcp(
        "personal_app",
        json!({"action":"find","target":"FixtureOne"}),
    );
    assert_eq!(found["data"]["windows"][0]["ref"], a);
    assert_eq!(found["data"]["windows"][0]["minimized"], true);
    let still_active = entry(&b);
    assert_eq!(ok(&["app", "read", &still_active], "")["text"], "Initial");
    ok(&["app", "focus", &a], "");
    wait(|| {
        (ok(&["app", "find", "FixtureOne"], "")["windows"][0]["minimized"] == false).then_some(())
    });
    let first_entry = entry(&a);
    assert_eq!(ok(&["app", "read", &first_entry], "")["text"], "Initial");
    let focused = mcp("personal_app", json!({"action":"focus","target":b}));
    assert_eq!(focused["status"], "verified", "{}", focused["code"]);
    let field = entry(&b);
    let read = mcp(
        "personal_app",
        json!({"action":"read","target":field,"range":"0:4"}),
    );
    assert_eq!(read["data"]["text"], "Init", "{}", read["code"]);
    let fields = mcp(
        "personal_app",
        json!({"action":"controls","target":b,"role":"entry"}),
    );
    let field = reference(&fields["data"]["controls"][0]);
    ok(&["type", field], "Updated Ω");
    let select = mcp("personal_select", json!({"ref":entry(&b),"range":"7:7"}));
    assert_eq!(select["status"], "verified", "{}", select["code"]);
    let insert = mcp("personal_insert", json!({"ref":entry(&b),"text":"!"}));
    assert_eq!(insert["status"], "verified", "{}", insert["code"]);
    let button = ok(&["app", "controls", &b, "button", "Finish"], "");
    ok(&["app", "press", reference(&button["controls"][0])], "");
    let result = second.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, "Updated! Ω\n".as_bytes());
    let original = entry(&a);
    assert_eq!(ok(&["app", "read", &original], "")["text"], "Initial");
    first.kill().unwrap();
    first.wait().unwrap();
    eprintln!("external GTK discovery, stale focus, scoped read, edit and press verified");
}

pub(super) fn native_window(bus: &Connection) {
    use serde_json::json;
    fs::write("Report.txt", "North Ω\nSouth").unwrap();
    let mut editor = Command::new("/usr/bin/kwrite")
        .env("QT_QPA_PLATFORM", "wayland")
        .arg("Report.txt")
        .spawn()
        .unwrap();
    let id = wait(|| {
        assert!(editor.try_wait().unwrap().is_none());
        let found = mcp(
            "personal_app",
            json!({"action":"find","target":"Report.txt"}),
        );
        found["data"]["windows"][0]["ref"]
            .as_str()
            .map(str::to_owned)
    });
    let status = Proxy::new(bus, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status").unwrap();
    let enabled: bool = status.get_property("IsEnabled").unwrap();
    if !enabled {
        let result = call(&["app", "controls", &id, "entry"], "");
        assert_eq!(result["code"], "accessibility_unavailable");
        // This is the throwaway bus. Simulate enabling desktop accessibility
        // while the external window stays open, without changing its process.
        status.set_property("IsEnabled", true).unwrap();
    }
    let entries = ok(&["app", "wait", &id, "entry"], "");
    let start = Instant::now();
    let read = ok(&["app", "read", reference(&entries["controls"][0])], "");
    eprintln!(
        "guest native read ms={} bytes={}",
        start.elapsed().as_millis(),
        read.to_string().len()
    );
    assert_eq!(read["text"], "North Ω\nSouth");
    let start = Instant::now();
    let controls = ok(&["app", "controls", &id, "button", "New"], "");
    eprintln!(
        "guest native filtered scan ms={} bytes={}",
        start.elapsed().as_millis(),
        controls.to_string().len()
    );
    let info = ok(&["app", "inspect", reference(&controls["controls"][0])], "");
    assert_eq!(info["controls"][0]["name"], "New");
    let quit = Proxy::new(
        bus,
        format!("org.kde.kwrite-{}", editor.id()),
        "/kwrite/MainWindow_1/actions/file_quit",
        "org.qtproject.Qt.QAction",
    )
    .unwrap();
    let _: () = quit.call("trigger", &()).unwrap();
    wait(|| editor.try_wait().ok().flatten());
    assert_eq!(
        call(&["app", "focus", &id], "")["code"],
        "application_unavailable"
    );
    eprintln!("native Wayland Qt external window, inspection and stale focus verified");
}
