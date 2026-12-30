//! Connect the viewer on an isolated X server to a real personal service.
//! Only the service's semantic API interacts with its disposable Wayland editor.
use super::*;

#[test]
#[ignore = "authorized personal editor launch, isolated viewer and no existing KWrite"]
fn viewer_live_personal() {
    assert_eq!(env::var("BDESK_PERSONAL_TEST").as_deref(), Ok("disposable"));
    assert_eq!(
        Command::new("/usr/bin/pgrep")
            .args(["-x", "kwrite"])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .code(),
        Some(1)
    );
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let bin = env::var("BDESK_TEST_BIN").unwrap();
    let mut outer = Workspace::at_size(&prefix, "2304x1440x24").unwrap();
    // Keep operator sockets and checkout proofs in this test's runtime only.
    let wayland = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap())
        .join(env::var_os("WAYLAND_DISPLAY").unwrap());
    let mut server = Command::new(&bin);
    server
        .args(["personal", "serve"])
        .env("XDG_RUNTIME_DIR", outer.dir.path())
        .env("WAYLAND_DISPLAY", wayland)
        .stdout(Stdio::null());
    outer.spawn(server).unwrap();
    until(|| handback::cli(&outer, &bin, "personal", &["status"], "")["status"] == "verified");
    let mut viewer = outer.command(&bin);
    viewer.arg("view").stdout(Stdio::inherit());
    outer.spawn(viewer).unwrap();
    let (_, x, y) = active(&outer);
    let run = |args: &[&str], text: &str| handback::cli(&outer, &bin, "personal", args, text);
    let ok = |args: &[&str], text: &str| {
        let result = run(args, text);
        assert_eq!(
            result["status"], "verified",
            "{} {}",
            args[0], result["code"]
        );
        result["data"].clone()
    };
    let file = outer.dir.path().join("handoff-personal.txt");
    ok(&["checkout"], "");
    let new = ok(&["new", file.to_str().unwrap()], "");
    let typed = ok(&["type", new["ref"].as_str().unwrap()], "Draft");
    let old = typed["ref"].as_str().unwrap();
    let click = |offset: i16, owner: &str| {
        let start = Instant::now();
        handback::panel_button(&outer, x, y, offset);
        until(|| ok(&["status"], "")["control"]["owner"] == owner);
        eprintln!("personal_{owner}_ms={}", start.elapsed().as_millis());
    };
    click(155, "stopped");
    assert_eq!(run(&["save", old], "")["code"], "stopped");
    thread::sleep(Duration::from_millis(400));
    click(349, "paused");
    ok(&["checkout"], "");
    assert_eq!(run(&["save", old], "")["code"], "observe_again");
    assert!(fs::read(&file).unwrap().is_empty());
    let fresh = ok(&["observe"], "");
    assert_eq!(fresh["characters"], 5);
    ok(&["save", fresh["ref"].as_str().unwrap()], "");
    assert_eq!(fs::read(file).unwrap(), b"Draft\n");
    let clean = ok(&["observe"], "");
    ok(&["close", clean["ref"].as_str().unwrap()], "");
    ok(&["release"], "");
}
