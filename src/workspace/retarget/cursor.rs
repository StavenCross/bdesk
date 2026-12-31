use super::*;

#[test]
#[ignore = "requires disposable staged workspace"]
fn viewer_tracks_edits_and_desktop_pointer() {
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "cursor").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let folder = tempfile::tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap()).unwrap();
    let mut desktop = DesktopState::start(crate::workspace::backend::Target::Private).unwrap();
    let crate::workspace::backend::Backend::Private(ws) = &desktop.backend else {
        panic!()
    };
    seat.get().unwrap().display = Some(ws.x.clone());
    let frame = || crate::workspace::view::fixture_frame(&seat)["pointer"].clone();
    let mut run = |op: &str, arg: &str, text: &str| {
        desktop
            .dispatch(&who, &seat, &proof, op, arg, text)
            .unwrap()
    };
    let open = run(
        "new",
        folder.path().join("example.txt").to_str().unwrap(),
        "",
    );
    run("type", open["ref"].as_str().unwrap(), "Hello");
    let focus = frame();
    assert!(focus["x"].is_number(), "missing editor cue");
    run("shortcut", "editor", "End");
    let before = seat.get().unwrap().pointer;
    run("keys", "editor", " World");
    assert!(
        before != seat.get().unwrap().pointer,
        "typing should renew the five-second cue"
    );
    assert_eq!(frame(), focus);
    run("pointer", "desktop", "hover:120,240");
    assert_eq!(frame(), serde_json::json!({"x":120,"y":240}));
    let fields = run("app", "focused", r#"["editor","entry",null]"#);
    let field = fields["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "entry")
        .unwrap();
    assert_eq!(frame(), focus, "focus query should relocate the cue");
    run("type", field["ref"].as_str().unwrap(), "Second");
    assert_eq!(frame(), focus, "native entry edit");
    seat.operator("stop").unwrap();
    assert!(frame().is_null());
}
