//! Copy a GTK icon caption to a Qt document through the public tools.
use super::*;
#[test]
#[ignore = "isolated private desktop with gtk3-icon-browser and KWrite"]
fn icon_search() {
    let (outer, bin) = checked_out_service();
    let ok = |args: &[&str], text: &str| {
        let verb = if args[0] == "app" { args[1] } else { args[0] };
        let reply = handback::cli(&outer, &bin, "private", args, text);
        assert_eq!(reply["status"], "verified", "{verb} {}", reply["code"]);
        reply["data"].clone()
    };
    let launch = ok(&["app", "launch", "gtk3-icon-browser"], "");
    let id = launch["app"].as_str().unwrap();
    let ready = ok(&["app", "controls", id], "");
    eprintln!("initial bytes {}", ready.to_string().len());
    // The browser uses type-to-search. Let the toolkit present its entry.
    ok(&["shortcut", id, "x"], "");
    let fields = ok(&["app", "wait", id, "entry"], "");
    ok(
        &["type", fields["controls"][0]["ref"].as_str().unwrap()],
        "document-open",
    );
    let started = std::time::Instant::now();
    let result = ok(&["app", "wait", id, "icon", "document-open"], "");
    assert_eq!(result["controls"].as_array().unwrap().len(), 1);
    eprintln!(
        "match {}ms {} bytes",
        started.elapsed().as_millis(),
        result.to_string().len()
    );
    let icon = result["controls"][0]["ref"].as_str().unwrap();
    let click = client::request(&outer, &bin, "double-click", icon);
    assert_eq!(click["status"], "verified", "{}", click["code"]);
    let details = ok(&["app", "wait", id, "button", "Copy to Clipboard"], "");
    assert_eq!(details["surface"], "dialog");
    let copy = details["controls"][0]["ref"].as_str().unwrap();
    ok(&["app", "press", copy], "");
    ok(&["shortcut", id, "Escape"], "");
    assert_eq!(ok(&["app", "wait", id, "entry"], "")["surface"], "window");
    // Paste into a separate Qt process and independently check the actual caption.
    let editor = ok(&["app", "launch", "org.kde.kwrite"], "");
    let qt = editor["app"].as_str().unwrap();
    ok(&["app", "wait", qt, "button", "New"], "");
    ok(&["shortcut", qt, "Ctrl+N"], "");
    ok(&["app", "wait", qt, "entry"], "");
    ok(&["shortcut", qt, "Ctrl+V"], "");
    let focus = ok(&["app", "focused", qt, "entry"], "");
    let field = focus["controls"][0]["ref"].as_str().unwrap();
    let read = client::request(&outer, &bin, "read", field);
    assert_eq!(read["status"], "verified", "{}", read["code"]);
    assert!(read["data"]["text"] == "document-open");
}
