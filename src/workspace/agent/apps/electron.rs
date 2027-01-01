use super::*;
#[test]
#[ignore = "requires a local Electron binary and disposable private display"]
fn embedded_document_actions() {
    let mut state = DesktopState::start(Target::Private).unwrap();
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "visual").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let Backend::Private(ws) = &mut state.backend else {
        panic!()
    };
    let file = ws.dir.path().join("app.cjs");
    std::fs::write(&file, r#"const {app,BrowserWindow}=require("electron");
app.whenReady().then(()=>{
 global.win=new BrowserWindow({width:520,height:350});
 win.loadURL("data:text/html,"+encodeURIComponent('<title>Sample</title><div role=list><div role=listitem onmousedown="feedback.innerText+=event.button" oncontextmenu="return false" onwheel="feedback.innerText+=Math.sign(event.deltaY)" aria-selected=true aria-label="Project updates" onclick="this.textContent=456;this.ariaLabel=456">Selected</div></div><button autofocus onclick="this.textContent=123">Count</button><span>Ready</span><p>'+ 'Long accessible paragraph '.repeat(8).trim() +'</p><input aria-label="Toggle" type=checkbox><input type=checkbox><button style="width:40px;height:30px"></button><input type=password aria-label="Secret"><div contenteditable="true" role="textbox" aria-label="Compose"><div><span>Spring meadow</span></div></div><h3 id=feedback style="position:fixed;bottom:0;right:0">Events</h3>'));
});"#).unwrap();
    let mut command = ws.command(std::env::var_os("BDESK_TEST_ELECTRON").unwrap());
    crate::workspace::agent::electron(&mut command);
    command.arg(file);
    let pid = ws.spawn(command).unwrap();
    state.apps.push(App {
        session: None,
        owner: who.clone(),
        id: "fixture".into(),
        pid,
        name: "synthetic".into(),
    });
    let desktop = &state.desktop;
    let scan = || desktop.web_controls(pid, false);
    let controls = wait(
        || {
            scan()
                .ok()
                .filter(|rows| rows.iter().any(|c| c.name == "Count"))
        },
        "document",
    )
    .unwrap_or_else(|_| {
        panic!(
            "document unavailable {:?}",
            scan().map(|v| v.iter().map(|c| c.role).collect::<Vec<_>>())
        )
    });
    assert!(
        !desktop
            .controls(pid)
            .unwrap_or_default()
            .iter()
            .any(|c| c.name == "Count")
    );
    assert!(!controls.iter().any(|c| c.name == "Secret"));
    let compose = controls.iter().find(|c| c.name == "Compose").unwrap();
    let nested = desktop.read_entry(pid, compose, "").unwrap();
    assert_eq!(nested["text"], "Spring meadow", "{nested}");
    assert_eq!(nested["source"], "nested");
    assert_eq!(
        desktop.read_entry(pid, compose, "0:1").unwrap()["text"],
        "\u{fffc}"
    );
    let label = controls.iter().find(|c| c.name == "Ready").unwrap();
    assert_eq!(desktop.read_entry(pid, label, "").unwrap()["text"], "Ready");
    let long = controls
        .iter()
        .find(|c| c.name.starts_with("Long accessible"))
        .expect("long web label");
    assert_eq!(
        desktop.read_entry(pid, long, "").unwrap()["text"],
        "Long accessible paragraph ".repeat(8).trim()
    );
    let mut plan = |steps: Value| {
        state
            .plan(&who, &seat, &proof, "fixture", &steps.to_string(), &|| true)
            .unwrap()
    };
    for compact in [false, true] {
        let query =
            json!({"action":"web","role":"label","search":"long accessible","compact":compact});
        let preview = plan(json!([query]));
        assert_eq!(preview["completed"], 1, "{preview}");
        let page = &preview["last"];
        let row = &page["controls"][0];
        let attrs = if compact { &row[3] } else { row };
        assert_eq!(attrs["name_truncated"], true);
        assert!(page["detail_hint"].as_str().unwrap().contains("inspect"));
        let full = plan(json!([query,{"action":"inspect","target":"previous"}]));
        assert_eq!(full["last"]["native"]["name"], long.name, "{full}");
    }
    let navigation = plan(json!([
        {"action":"web","name":"Count"},
        {"action":"shortcut","keys":"Tab","check":{"name":"Toggle"}},
        {"action":"wait","role":"focused","name":"Toggle"},
        {"action":"shortcut","keys":"Shift+Tab"},
        {"action":"wait","role":"focused","name":"Count"}
    ]));
    assert_eq!(navigation["completed"], 5, "{navigation}");
    let query = r#"["fixture","focused",null]"#;
    let focused = |state: &mut DesktopState| {
        state
            .app(&who, &seat, &proof, ("web", query, ""), || true)
            .unwrap()["controls"]
            .clone()
    };
    assert_eq!(focused(&mut state)[0]["name"], "Count");
    state
        .shortcut(&who, &seat, &proof, "fixture", "Tab")
        .unwrap();
    wait(
        || (focused(&mut state)[0]["name"] == "Toggle").then_some(()),
        "tab",
    )
    .unwrap();
    state
        .shortcut(&who, &seat, &proof, "fixture", "Shift+Tab")
        .unwrap();
    wait(
        || (focused(&mut state)[0]["name"] == "Count").then_some(()),
        "backtab",
    )
    .unwrap();
    let desktop = &state.desktop;
    let scan = || desktop.web_controls(pid, false);
    let button = controls.iter().find(|c| c.name == "Count").unwrap();
    desktop.press(pid, button, || Ok(())).unwrap();
    wait(
        || scan().ok()?.into_iter().find(|c| c.name == "123"),
        "effect",
    )
    .unwrap();
    let mut call = |op: &str, arg: &str| state.app(&who, &seat, &proof, (op, arg, ""), || true);
    let result = call("web", "fixture").unwrap();
    let unnamed = |role: &str| {
        result["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["role"] == role && r["name"] == "")
            .unwrap()["ref"]
            .as_str()
            .unwrap()
    };
    let check = unnamed("checkbox");
    assert_ne!(check, unnamed("button"));
    assert_eq!(call("press", check).unwrap()["checked"], true);
    assert!(call("press", check).is_err());
    let result = call("web", "fixture").unwrap();
    let row = result["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Toggle")
        .unwrap();
    let id = row["ref"].as_str().unwrap();
    assert_eq!(call("press", id).unwrap()["checked"], true);
    assert!(call("press", id).is_err());

    // The row starts selected. Only an actual pointer click opens it.
    let result = state
        .dispatch(
            &who,
            &seat,
            &proof,
            "plan",
            "fixture",
            &json!([
                {"action":"web","role":"list item","search":"Project updates"},
                {"action":"click","target":"previous"},
                {"action":"wait","name":"456"}
            ])
            .to_string(),
        )
        .unwrap();
    assert_eq!(result["completed"], 3, "{result}");
    assert!(result.get("map_info").is_none());
    assert!(result.get("plan_hint").is_some());
    assert!(result.get("observation").is_none());
    let id = result["last"]["controls"][0]["ref"].as_str().unwrap();
    let receipt = state
        .dispatch(&who, &seat, &proof, "app", "hover", id)
        .unwrap();
    let row = receipt["observation"]["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "456")
        .unwrap();
    let next = row["ref"].as_str().unwrap();
    assert!(
        state
            .dispatch(&who, &seat, &proof, "app", "inspect", next)
            .is_ok()
    );

    let checked = state
        .dispatch(
            &who,
            &seat,
            &proof,
            "plan",
            "fixture",
            &json!([
                {"action":"web","role":"list item","name":"456"},
                {"action":"click","target":"previous","check":{"role":"list item","name":"456"}}
            ])
            .to_string(),
        )
        .unwrap();
    assert_eq!(checked["last"]["checked"], true, "{checked}");
    assert_eq!(checked["observation"]["controls"][0]["name"], "456");
    let mut events = String::from("Events00");
    for (action, expected) in [
        ("hover", ""),
        ("double-click", "00"),
        ("right-click", "2"),
        ("scroll-down", "1"),
        ("scroll-up", "-1"),
        ("click", "0"),
    ] {
        events.push_str(expected);
        let result = state
            .dispatch(
                &who,
                &seat,
                &proof,
                "plan",
                "fixture",
                &json!([
                    {"action":"web","name":"456","role":"list item"},
                    {"action":action,"role":"list item","name":"456"},
                    {"action":"wait","role":"heading","name":events}
                ])
                .to_string(),
            )
            .unwrap();
        assert_eq!(result["completed"], 3, "{action} {result}");
        // Repeat through standalone control dispatch and count actual DOM events.
        let mut call = |op: &str, arg: &str| state.dispatch(&who, &seat, &proof, "app", op, arg);
        let list = call("web", r#"["fixture","list item","456"]"#).unwrap();
        let id = list["controls"][0]["ref"].as_str().unwrap();
        let receipt = call(action, id).unwrap();
        assert!(receipt["observation"]["controls"].is_array());
        events.push_str(expected);
        let query = json!(["fixture", "heading", events]).to_string();
        wait(
            || (!call("web", &query).ok()?["controls"].as_array()?.is_empty()).then_some(()),
            "input event",
        )
        .unwrap();
    }
    // A late change of accessibility peer invalidates the page before publication.
    let Backend::Private(ws) = &state.backend else {
        panic!()
    };
    let surface = Surface::current(ws, pid).unwrap();
    let native = discovery::Selected::Private(surface, false, pid);
    let mut page = state.desktop.control_page(pid, false, true, 0).unwrap();
    page.controls.clear();
    assert_eq!(
        native.learn_page(&state, &who, pid + 1, &page, || Ok(())),
        Err(STALE)
    );
}
