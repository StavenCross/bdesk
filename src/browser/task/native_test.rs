//! Real selected page in the disposable fork fixture. No user pages or accounts.
use super::*;

pub(super) fn interact(task: &mut Task) {
    let names = task.native("tools", &[]).unwrap();
    assert!(
        names["tools"]
            .as_array()
            .unwrap()
            .contains(&json!("browser_click"))
    );
    let schema = task
        .native("describe", &["browser_snapshot".into()])
        .unwrap();
    assert!(
        schema["inputSchema"]["properties"]
            .get("filename")
            .is_none()
    );
    assert!(
        task.native("call", &["browser_close".into(), "{}".into()])
            .is_err()
    );
    assert!(
        task.native(
            "call",
            &["browser_snapshot".into(), r#"{"filename":"test"}"#.into()]
        )
        .is_err()
    );
    assert_eq!(
        task.native("call", &["browser_find".into(), "{}".into()])
            .unwrap_err(),
        ("refused", "browser_read_failed")
    );
    let mut call = |name: &str, args: Value| {
        task.native("call", &[name.into(), args.to_string()])
            .unwrap()
    };
    let page = call("browser_snapshot", json!({}));
    let text = page["content"][0]["text"].as_str().unwrap();
    let target = |name: &str| {
        text.lines()
            .find(|line| line.contains(name) && line.contains("[ref="))
            .unwrap()
            .split_once("[ref=")
            .unwrap()
            .1
            .split(']')
            .next()
            .unwrap()
    };
    call(
        "browser_type",
        json!({"target":target("Original"),"text":"Native"}),
    );
    call(
        "browser_select_option",
        json!({"target":target("Color"),"values":["blue"]}),
    );
    call("browser_click", json!({"target":target("Apply")}));
    assert!(
        call("browser_snapshot", json!({}))
            .to_string()
            .contains("Native-blue")
    );
}
