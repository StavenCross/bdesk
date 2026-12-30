use super::*;

#[test]
#[ignore = "two disposable displays and staged viewer"]
fn viewer_returns_idle_desktop_to_prior_agent() {
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let mut inner = crate::workspace::compatibility::start("Idle editor");
    let editor = active(&inner).0;
    let mut prompt = inner.command("/usr/bin/zenity");
    prompt.args(["--question", "--text=Allow fixture?"]);
    inner.spawn(prompt).unwrap();
    until(|| active(&inner).0 != editor);
    let mut outer = Workspace::start(&prefix).unwrap();
    let seat = display_seat(&outer, &inner);
    let who = bdesk::checkout::Session::new("codex", "Fixture", &bdesk::checkout::nonce().unwrap())
        .unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let mut viewer = outer.command(&env::var("BDESK_TEST_BIN").unwrap());
    viewer.arg("view").env("BDESK_IDLE_SECONDS", "1");
    outer.spawn(viewer).unwrap();
    let (id, x, y) = active(&outer);
    thread::sleep(Duration::from_millis(400));
    for (kind, key, px, py) in [(6, 0, x + 200, y + 150), (4, 1, 0, 0), (5, 1, 0, 0)] {
        outer
            .x
            .xtest_fake_input(kind, key, 0, outer.x.setup().roots[0].root, px, py, 0)
            .unwrap()
            .check()
            .unwrap();
    }
    until(|| ready_to_type(&outer, id));
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "human"
    );
    crate::workspace::compatibility::chord(&inner, &[9]);
    until(|| active(&inner).0 == editor);
    until(|| seat.operator("status").unwrap()["control"]["owner"] == "agent");
    assert!(seat.begin(&who, &proof, "append").is_err());
    // Exercise a GTK child and Chrome in the same checkout. Returning from
    // either surface must rotate the proof without changing the prior owner.
    let ticket = service::runtime().unwrap().join(&who.binding);
    until(|| ticket.is_file());
    for browser in [false, true] {
        let old = fs::read_to_string(&ticket).unwrap();
        let prior = active(&inner).0;
        if browser {
            let profile = inner.dir.path().join("idle-fixture");
            fs::create_dir(&profile).unwrap();
            inner
                .launch_chrome(&profile, || Ok(()), "about:blank")
                .unwrap();
        } else {
            inner
                .spawn(inner.command("/usr/bin/gtk3-widget-factory"))
                .unwrap();
        }
        until(|| active(&inner).0 != prior);
        for (kind, key, px, py) in [(6, 0, x + 200, y + 150), (4, 1, 0, 0), (5, 1, 0, 0)] {
            outer
                .x
                .xtest_fake_input(kind, key, 0, outer.x.setup().roots[0].root, px, py, 0)
                .unwrap()
                .check()
                .unwrap();
        }
        until(|| seat.operator("status").unwrap()["control"]["owner"] == "human");
        until(|| seat.operator("status").unwrap()["control"]["owner"] == "agent");
        assert!(seat.begin(&who, &old, "append").is_err());
        until(|| fs::read_to_string(&ticket).is_ok_and(|now| now != old));
    }
    let renewed = fs::read_to_string(&ticket).unwrap();
    fs::remove_file(ticket).unwrap();
    assert!(seat.begin(&who, &renewed, "append").is_ok());
}
