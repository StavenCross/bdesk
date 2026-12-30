//! Fresh child processes only. No host application or input.
use super::*;
mod client;
mod icons;

fn checked_out_service() -> (Workspace, String) {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::start(&prefix).unwrap();
    let mut server = outer.command(&bin);
    server
        .args(["private", "serve"])
        .env("BDESK_TEST_PREFIX", &prefix);
    outer.spawn(server).unwrap();
    let call = |args: &[&str]| handback::cli(&outer, &bin, "private", args, "");
    until(|| call(&["status"])["status"] == "verified");
    assert_eq!(call(&["checkout"])["status"], "verified");
    (outer, bin)
}

#[test]
#[ignore = "disposable display and service"]
fn native_agent_controls() {
    let (outer, bin) = checked_out_service();
    let call = |args: &[&str]| handback::cli(&outer, &bin, "private", args, "");
    let app = |op: &str, arg: &str| {
        let result = call(&["app", op, arg]);
        assert_eq!(result["status"], "verified", "{op} {}", result["code"]);
        result["data"].clone()
    };
    let available = app("list", "available");
    let ids = available["ids"].as_array().unwrap();
    assert!(ids.iter().any(|id| id == "gtk3-widget-factory"));
    assert!(ids.windows(2).all(|w| w[0].as_str() < w[1].as_str()));
    assert_eq!(app("list", "owned")["apps"], serde_json::json!([]));
    let file = outer.dir.path().join("synthetic.txt");
    assert_eq!(call(&["new", file.to_str().unwrap()])["status"], "verified");
    let absent = call(&[
        "app",
        "controls",
        "editor",
        "button",
        "No such synthetic button",
    ]);
    assert_eq!(absent["data"]["controls"], serde_json::json!([]));
    let timeout = call(&[
        "app",
        "wait",
        "editor",
        "button",
        "No such synthetic button",
    ]);
    assert_eq!(timeout["code"], "controls_not_ready");
    let qt = call(&["app", "controls", "editor", "button", "New"])["data"].clone();
    assert_eq!(qt["controls"].as_array().unwrap().len(), 1);
    let detail = app("inspect", qt["controls"][0]["ref"].as_str().unwrap());
    assert_eq!(detail["controls"][0]["name"], "New");
    assert!((2..=5).contains(&detail["controls"].as_array().unwrap().len()));
    assert!(
        detail["actions"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("click"))
    );
    let new = detail["controls"][0]["ref"].as_str().unwrap();
    let point = app("hover", new);
    assert!(point["x"].is_number());
    assert_eq!(call(&["app", "press", new])["status"], "refused");
    assert_eq!(
        call(&["app", "launch", "../bin/false"])["status"],
        "refused"
    );
    assert_eq!(
        call(&["shortcut", "editor", "Ctrl+O"])["status"],
        "verified"
    );
    let cancel = call(&["app", "wait", "editor", "button", "Cancel"]);
    assert_eq!(cancel["data"]["surface"], "dialog", "{}", cancel["code"]);
    let dismiss = cancel["data"]["controls"][0]["ref"].as_str().unwrap();
    app("press", dismiss);
    let gtk = app("launch", "gtk3-widget-factory");
    let id = gtk["app"].as_str().unwrap();
    assert_eq!(app("list", "owned")["apps"][0]["app"], id);
    let tree = app("controls", id);
    assert_eq!(tree["surface"], "window");
    let checkbox = tree["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "checkbox" && c["enabled"] == true)
        .unwrap();
    let toggle = checkbox["ref"].as_str().unwrap();
    let mcp = |action: &str, target: &str| client::request(&outer, &bin, action, target);
    let now = std::time::Instant::now();
    let nearby = mcp("inspect", toggle);
    eprintln!(
        "inspect ms={} bytes={}",
        now.elapsed().as_millis(),
        nearby.to_string().len()
    );
    assert!(
        nearby["data"]["actions"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("press"))
    );
    let toggle = nearby["data"]["controls"][0]["ref"].as_str().unwrap();
    let reply = mcp("press", toggle);
    assert_eq!(reply["status"], "verified", "{}", reply["code"]);
    let changed = &reply["data"];
    assert_ne!(changed["checked"], checkbox["checked"]);
    assert!(changed["checked"].is_boolean());
    let stale = mcp("press", toggle);
    assert_eq!(stale["status"], "refused");
    assert_eq!(stale["recovery"]["operation"], "press");
    let window = app("window", id);
    assert!(window["width"].as_i64().unwrap() > 48);
    mcp("crop", window["ref"].as_str().unwrap());
    assert_eq!(call(&["app", "window", "editor"])["status"], "refused");
    let window = mcp("window", id);
    let reference = window["data"]["ref"].as_str().unwrap();
    let crop = call(&["crop", reference, "1,1,64,48"]);
    assert!(crop["data"]["png"].as_str().unwrap().starts_with("iVBOR"));
    assert_eq!(call(&["click", reference, "1,1"])["status"], "refused");
    let inventory = mcp("list", "available");
    assert!(inventory["data"]["ids"] == available["ids"]);
    let fields = app("controls", id);
    let entries = |v: &serde_json::Value| {
        v["controls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["role"] == "entry" && c["enabled"] == true)
            .count()
    };
    let entry = fields["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "entry" && c["enabled"] == true)
        .expect("empty GTK entry")["ref"]
        .as_str()
        .unwrap();
    let input = "Fixture Ω 🐧";
    let fill = || handback::cli(&outer, &bin, "private", &["type", entry], input);
    let result = mcp("type", entry);
    assert_eq!(result["status"], "verified", "{}", result["code"]);
    assert_eq!(result["data"]["filled"], true);
    assert!(!result.to_string().contains(input));
    assert_eq!(fill()["status"], "refused");
    let after = app("controls", id);
    assert!(!after.to_string().contains(input));
    assert_eq!(entries(&after), entries(&fields));
    let field = || {
        let controls = app("controls", id);
        controls["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["role"] == "entry" && c["enabled"] == true)
            .unwrap()["ref"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(app("read", &field())["text"], input);
    assert_eq!(mcp("shortcut", "editor")["status"], "refused");
    // Semantic replacement need not move keyboard focus.
    assert_eq!(mcp("focus", &field())["status"], "verified");
    let shortcut = mcp("shortcut", id);
    assert_eq!(shortcut["data"]["dispatched"], true, "{}", shortcut["code"]);
    assert_eq!(app("read", &field())["selected_text"], input);
    let word = "abcdefghij".repeat(8);
    handback::cli(&outer, &bin, "private", &["type", &field()], &word);
    let dbl = mcp("double-click", &field());
    assert_eq!(dbl["data"]["dispatched"], true, "{}", dbl["code"]);
    assert_eq!(app("read", &field())["selected_text"], word);
    let long = "x".repeat(1024) + "tail Ω";
    assert_eq!(
        handback::cli(&outer, &bin, "private", &["type", &field()], &long)["status"],
        "verified"
    );
    assert_eq!(app("read", &field())["truncated"], true);
    let tail = mcp("tail", &field());
    assert_eq!(tail["data"]["text"], "tail Ω");
    assert!(tail.to_string().len() < 300);
    assert_eq!(
        call(&["app", "read", &field(), "0:1025"])["code"],
        "invalid_range"
    );
    let replacement = "Replacement Ω";
    let reply = handback::cli(&outer, &bin, "private", &["type", &field()], replacement);
    assert_eq!(reply["data"]["status"], "dispatched");
    assert_eq!(mcp("read", &field())["data"]["text"], replacement);
    let select = |range: &str| {
        let result = call(&["select", &field(), range]);
        assert_eq!(result["status"], "verified", "{}", result["code"]);
    };
    assert_eq!(mcp("select", &field())["status"], "verified");
    let read = app("read", &field());
    assert_eq!(read["selection"], serde_json::json!([0, 4]));
    assert_eq!(read["selected_text"], "Repl");
    select("4:4");
    assert_eq!(app("read", &field())["caret"], 4);
    assert_eq!(mcp("insert", &field())["status"], "verified");
    let result = handback::cli(&outer, &bin, "private", &["append", &field()], " 🦀");
    assert_eq!(result["status"], "verified", "{}", result["code"]);
    assert_eq!(app("read", &field())["text"], "Repl!acement Ω 🦀");
    assert_eq!(mcp("clear", &field())["data"]["filled"], true);
    assert_eq!(app("read", &field())["text"], "");
    assert_eq!(call(&["app", "focus", "not-owned"])["status"], "refused");
    assert_eq!(app("focus", "editor")["focused"], true);
    let named = mcp("named", "editor");
    assert_eq!(named["data"]["controls"].as_array().unwrap().len(), 1);
    assert_eq!(named["data"]["controls"][0]["name"], "New");
    let background = app("list", "owned");
    assert_eq!(background["apps"][0]["focused"], false);
    assert_eq!(background["apps"][0]["state"], "background");
    assert_eq!(
        call(&["app", "controls", id])["code"],
        "application_not_focused"
    );
    assert_eq!(app("focus", id)["focused"], true);
    let active = app("list", "owned");
    assert_eq!(active["apps"][0]["focused"], true);
    assert_eq!(active["apps"][0]["state"], "focused");
    // Keep the first GTK app and editor alive while replacing a second instance.
    let second = app("launch", "gtk3-widget-factory");
    let other = second["app"].as_str().unwrap();
    assert_eq!(app("wait", other)["surface"], "window");
    assert_eq!(
        call(&["shortcut", id, "Ctrl+Q"])["code"],
        "application_not_focused"
    );
    assert_eq!(call(&["shortcut", other, "Ctrl+Q"])["status"], "verified");
    until(|| app("list", "owned")["apps"].as_array().unwrap().len() == 1);
    assert_eq!(app("list", "owned")["apps"][0]["app"], id);
    let gone = call(&["app", "controls", other]);
    assert_eq!(gone["code"], "application_unavailable");
    let replacement = app("launch", "gtk3-widget-factory");
    let fresh = replacement["app"].as_str().unwrap();
    assert_ne!(fresh, other);
    assert_eq!(app("wait", fresh)["surface"], "window");
    assert_eq!(
        call(&["shortcut", other, "Ctrl+Q"])["code"],
        "application_unavailable"
    );
    assert_eq!(app("controls", fresh)["surface"], "window");
    assert_eq!(app("focus", "editor")["observation_required"], true);
    let observation = call(&["observe"]);
    assert_eq!(observation["status"], "verified");
    let typed = handback::cli(
        &outer,
        &bin,
        "private",
        &["type", observation["data"]["ref"].as_str().unwrap()],
        "After focus",
    );
    assert_eq!(typed["status"], "verified");
    assert_eq!(
        call(&["save", typed["data"]["ref"].as_str().unwrap()])["status"],
        "verified"
    );
    assert_eq!(fs::read(file).unwrap(), b"After focus\n");
    let saved = call(&["observe"]);
    assert_eq!(
        call(&["close", saved["data"]["ref"].as_str().unwrap()])["status"],
        "verified"
    );
    assert_eq!(call(&["release"])["status"], "verified");
}

mod dialogs;
