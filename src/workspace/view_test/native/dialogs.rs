//! Ordinary client operations on a disposable display only.
use super::*;
#[test]
#[ignore = "disposable private service with standalone and transient dialogs"]
fn focused_dialog_with_invisible_parent() {
    let (outer, bin) = checked_out_service();
    let call = |args: &[&str]| handback::cli(&outer, &bin, "private", args, "");
    let app = |op: &str, arg: &str| {
        let r = call(&["app", op, arg]);
        assert_eq!(r["status"], "verified", "{op} {}", r["code"]);
        r["data"].clone()
    };
    let search = app("launch", "org.kde.kfind");
    let id = search["app"].as_str().unwrap();
    let result = app("controls", id);
    assert_eq!(result["surface"], "dialog");
    let field = result["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "entry")
        .unwrap();
    let stale = field["ref"].as_str().unwrap();
    let tab = result["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "tab" && c["name"] == "Contents")
        .unwrap();
    app("press", tab["ref"].as_str().unwrap());
    let combo = call(&["app", "wait", id, "combo box", "All Files & Folders"]);
    let options = app(
        "options",
        combo["data"]["controls"][0]["ref"].as_str().unwrap(),
    );
    let files = options["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Files")
        .unwrap();
    assert_eq!(files["can_choose"], false);
    assert_eq!(
        call(&["app", "choose", files["ref"].as_str().unwrap()])["code"],
        "combo_selection_unavailable"
    );
    let archive = app("launch", "org.kde.ark");
    let next = archive["app"].as_str().unwrap();
    assert_eq!(app("controls", next)["surface"], "window");
    assert_ne!(call(&["app", "read", stale])["status"], "verified");
    assert_eq!(call(&["shortcut", next, "Ctrl+N"])["status"], "verified");
    let dialog = call(&["app", "wait", next, "entry"]);
    assert_eq!(dialog["data"]["surface"], "dialog", "{}", dialog["code"]);
    assert_eq!(call(&["release"])["status"], "verified");
}

#[test]
#[ignore = "isolated private profile, login secret service and editor"]
fn focus_editor_from_private_browser() {
    let (outer, bin) = checked_out_service();
    let ok = |args: &[&str], text: &str| {
        let result = handback::cli(&outer, &bin, "private", args, text);
        assert_eq!(
            result["status"], "verified",
            "{} {}",
            args[0], result["code"]
        );
        result["data"].clone()
    };
    let note = outer.dir.path().join("sample.txt");
    ok(&["new", note.to_str().unwrap()], "");
    ok(&["chrome"], "");
    ok(&["focus"], "");
    let observed = ok(&["observe"], "");
    let edit = ok(&["type", observed["ref"].as_str().unwrap()], "Synthetic");
    ok(&["save", edit["ref"].as_str().unwrap()], "");
    assert_eq!(fs::read(note).unwrap(), b"Synthetic\n");
    ok(&["release"], "");
}

#[test]
#[ignore = "GTK3 demo tree on isolated desktop"]
fn scoped_tree_is_bounded_and_does_not_activate() {
    let (outer, bin) = checked_out_service();
    let app = |op: &str, arg: &str| {
        let r = handback::cli(&outer, &bin, "private", &["app", op, arg], "");
        assert_eq!(r["status"], "verified", "{op} {}", r["code"]);
        r["data"].clone()
    };
    let launch = app("launch", "gtk3-demo");
    let id = launch["app"].as_str().unwrap();
    let first = app("controls", id);
    let cells = first["controls"].as_array().unwrap();
    assert!(cells.len() <= 64);
    assert_eq!(first["truncated"], true);
    // Expansion changes the number and order of cells. Always scope by
    // name instead of treating a truncated page as a stable row index.
    let cell = |name: &str| {
        let reply = handback::cli(
            &outer,
            &bin,
            "private",
            &["app", "controls", id, "table cell", name],
            "",
        );
        assert_eq!(reply["status"], "verified");
        reply["data"]["controls"].clone()
    };
    let parent = cell("Benchmark");
    assert_eq!(parent[0]["expanded"], false);
    let inspect = app("inspect", parent[0]["ref"].as_str().unwrap());
    assert!(inspect["native"]["advertised"].as_array().unwrap().len() > 1);
    app("expand", inspect["controls"][0]["ref"].as_str().unwrap());
    until(|| cell("Benchmark")[0]["expanded"] == true);
    let child = cell("Fishbowl");
    assert_eq!(
        app("read", child[0]["ref"].as_str().unwrap())["text"],
        "Fishbowl"
    );
    let parent = cell("Benchmark");
    app("collapse", parent[0]["ref"].as_str().unwrap());
    until(|| cell("Benchmark")[0]["expanded"] == false);
    assert!(cell("Fishbowl").as_array().unwrap().is_empty());
    assert_eq!(
        handback::cli(&outer, &bin, "private", &["release"], "")["status"],
        "verified"
    );
}
