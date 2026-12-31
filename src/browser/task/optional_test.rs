//! Only disposable page content. Browser coordinates are viewport pixels.
use super::*;
pub(super) fn optional(t: &mut Task, peer: &mut Task) -> Vec<PathBuf> {
    let sibling = |p: &mut Task| {
        p.native("call",&["browser_evaluate".into(),json!({"function":"()=>[innerWidth,innerHeight,matchMedia('(prefers-color-scheme: dark)').matches]"}).to_string()]).unwrap()
    };
    let before = sibling(peer);
    let mut files = Vec::new();
    let names = t.native("tools", &[]).unwrap();
    let names = names["tools"].as_array().unwrap();
    eprintln!("advertised {} native operations", names.len());
    for name in [
        "browser_take_screenshot",
        "browser_pdf_save",
        "browser_highlight",
        "browser_mouse_wheel",
        "browser_evaluate",
        "browser_emulate_media",
        "browser_resize",
    ] {
        assert!(names.contains(&json!(name)), "missing {name}");
    }
    let mut call = |name: &str, a: Value| {
        t.native("call", &[name.into(), a.to_string()])
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    };
    for (name, magic) in [
        ("browser_take_screenshot", b"\x89PNG".as_slice()),
        ("browser_pdf_save", b"%PDF".as_slice()),
    ] {
        let v = call(name, json!({}));
        let path = v["path"].as_str().unwrap();
        assert!(fs::read(path).unwrap().starts_with(magic));
        files.push(PathBuf::from(path));
    }
    let title = call("browser_evaluate", json!({"function":"()=>document.title"}));
    assert!(title.to_string().contains("BdeskChoice"));
    call("browser_emulate_media", json!({"colorScheme":"dark"}));
    call("browser_resize", json!({"width":720,"height":560}));
    let viewport = call(
        "browser_evaluate",
        json!({"function":"()=>(innerWidth===720 && innerHeight===560 && matchMedia('(prefers-color-scheme: dark)').matches) ? 'confirmed-viewport' : 'unexpected'"}),
    );
    assert!(viewport.to_string().contains("confirmed-viewport"));
    assert_eq!(before, sibling(peer));
    let snapshot = call("browser_snapshot", json!({}));
    let r = snapshot["content"][0]["text"]
        .as_str()
        .unwrap()
        .lines()
        .find(|s| s.contains("Original") && s.contains("[ref="))
        .unwrap()
        .split_once("[ref=")
        .unwrap()
        .1
        .split(']')
        .next()
        .unwrap();
    call("browser_highlight", json!({"target":r}));
    call("browser_hide_highlight", json!({}));
    call("browser_mouse_move_xy", json!({"x":10,"y":240}));
    call("browser_mouse_click_xy", json!({"x":10,"y":240}));
    call(
        "browser_mouse_drag_xy",
        json!({"startX":10,"startY":240,"endX":40,"endY":240}),
    );
    call("browser_mouse_down", json!({}));
    call("browser_mouse_up", json!({}));
    call("browser_mouse_wheel", json!({"deltaX":0,"deltaY":150}));
    let net = call("browser_network_requests", json!({}));
    assert!(net["requests"].is_array());
    let console = call("browser_console_messages", json!({}));
    assert!(
        console["summary"]
            .as_str()
            .is_some_and(|x| x.starts_with("Total messages:"))
    );
    files
}

pub(super) fn diagnostics(t: &mut Task) {
    let mut call =
        |name: &str, args: Value| t.native("call", &[name.into(), args.to_string()]).unwrap();
    let list = call("browser_network_requests", json!({"static":true}));
    let index = list["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["origin"]
                .as_str()
                .is_some_and(|v| v.starts_with("http://127.0.0.1"))
        })
        .expect("synthetic document request")["index"]
        .clone();
    let detail = call("browser_network_request", json!({"index":index}));
    assert_eq!(detail["requests"][0]["status"], "200");
    assert_eq!(detail["requests"][0]["index"], index);
}
