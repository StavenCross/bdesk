//! Synthetic chooser test, with a fresh profile and unpacked Bdesk extension.
use super::*;
#[path = "picker_pages.rs"]
pub(super) mod fixture;
use fixture::pages;

#[test]
#[ignore = "isolated Chrome for Testing, staged Openbox and Playwright extension files"]
fn disposable_picker() {
    run_picker(false, false);
}

#[test]
#[ignore = "isolated Chrome for Testing with disposable companion and official picker"]
fn disposable_group_picker() {
    run_picker(true, false);
}

#[test]
#[ignore = "isolated official extension with human navigation and close"]
fn disposable_picker_handoff() {
    run_picker(false, true);
}

#[test]
#[ignore = "disposable official extension with an independent tab observer"]
fn disposable_picker_last_tab() {
    run_picker(true, true);
}

fn run_picker(group: bool, handoff: bool) {
    let (command, desktop) = crate::workspace::isolated_commands();
    let chrome = env::var("BDESK_CHROME_FOR_TESTING").unwrap();
    let mut ext = env::var("BDESK_TEST_EXTENSION").unwrap();
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    if group {
        let lab = root.join("lab");
        std::fs::create_dir(&lab).unwrap();
        let write = |name: &str, data: &str| std::fs::write(lab.join(name), data).unwrap();
        write(
            "manifest.json",
            r#"{"manifest_version":3,"name":"Bdesk disposable placement","version":"1","permissions":["storage","tabGroups"],"background":{"service_worker":"start.js"}}"#,
        );
        write(
            "start.js",
            r#"chrome.runtime.onInstalled.addListener(()=>chrome.windows.create({url:chrome.runtime.getURL("lab.html"),type:"popup",focused:false}))"#,
        );
        write(
            "lab.html",
            r#"<title>BdeskLab</title><script src="worker.js"></script><script src="placement.js"></script>"#,
        );
        write(
            "worker.js",
            include_str!("../../../design/companion/worker.js"),
        );
        write(
            "placement.js",
            &format!(
                "const observeClose = {handoff};\n{}",
                include_str!("../../../design/companion/placement.js")
            ),
        );
        ext.push_str(&format!(",{}", lab.display()));
    }
    let url = "data:text/html,%3Ctitle%3EBdeskChoice%3C/title%3E%3Cinput%20aria-label=Original%3E";
    fixture::enable_accessibility(&command);
    let mut launch = command(&chrome);
    launch
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--disable-background-networking",
            "--force-renderer-accessibility=complete",
            "--ozone-platform=x11",
            "--password-store=basic",
        ])
        .arg(format!("--user-data-dir={}", root.display()))
        .arg(format!("--disable-extensions-except={ext}"))
        .arg(format!("--load-extension={ext}"))
        .arg(url);
    let x = |args: &[&str]| {
        let result = command("/usr/bin/timeout")
            .args(["6", "/usr/bin/xdotool"])
            .args(args)
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(result.status.success(), "{args:?}");
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let wait = |name: &str| x(&["search", "--onlyvisible", "--sync", "--name", name]);
    let choose = |pid, second: bool| {
        let mut node = Client::provider(command("/usr/bin/node")).unwrap();
        node.args(["--executable-path", &chrome, "--user-data-dir"])
            .arg(root);
        let lifetime = crate::browser::profile::browser_lifetime(root.to_owned(), pid);
        let connect = move || Client::personal(false, (node, lifetime), true);
        let worker =
            thread::spawn(move || Task::attach((group && !second).then_some(url), connect));
        wait("^Connect to Playwright");
        let start = Instant::now();
        let find = |text: &str| {
            loop {
                let controls = desktop.controls(pid);
                let count = controls.as_ref().map(Vec::len).map_err(|e| *e);
                if let Ok(controls) = controls
                    && let Some(control) = controls.into_iter().find(|c| {
                        (c.role == "checkbox"
                            && text == "BdeskChoice"
                            && if group {
                                c.name.starts_with(if second {
                                    "BdeskSecondFixture"
                                } else {
                                    "BdeskFixtureGroup"
                                })
                            } else {
                                c.name.starts_with(text) && c.name.contains("Original")
                            })
                            || (c.role == "button" && c.name == "Allow" && text == "Allow")
                    })
                {
                    return control;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(6),
                    "missing {text}, controls {count:?}"
                );
                thread::sleep(Duration::from_millis(100));
            }
        };
        for label in ["BdeskChoice", "Allow"] {
            let control = find(label);
            let (left, y, w, h) = desktop.control_bounds(pid, &control).unwrap();
            x(&[
                "mousemove",
                &(left + w / 2).to_string(),
                &(y + h / 2).to_string(),
                "click",
                "1",
            ]);
        }
        worker.join().unwrap().unwrap()
    };
    let pick = |pid| choose(pid, false);
    let retired = (!group && !handoff).then(|| fixture::restart(&mut launch, pick, x));
    let mut child = launch.spawn().unwrap();
    let original = wait("^BdeskChoice");
    for heading in ["CopyA", "CopyB"] {
        assert!(
            command(&chrome)
                .arg(format!("--user-data-dir={}", root.display()))
                .args(["--ozone-platform=x11", "--new-window"])
                .arg(url.replace("Original", heading))
                .status()
                .unwrap()
                .success()
        );
    }
    let start = Instant::now();
    let windows = loop {
        let windows = wait("^BdeskChoice");
        if windows.lines().count() == 3 {
            break windows;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(30));
    };
    x(&["windowminimize", "--sync", &original]);
    let other = windows.lines().find(|id| *id != original).unwrap();
    if group {
        wait("^BdeskBound");
    }
    x(&["windowactivate", "--sync", other]);
    assert_eq!(x(&["getactivewindow"]), other);
    assert_eq!(wait("^BdeskChoice").lines().count(), 2);
    let mut task = pick(child.id());
    if let Some(old) = retired {
        assert_ne!(task.reference, old);
    }
    if group && handoff {
        let reference = task.reference.clone();
        let mut session = Private::guest(task);
        session.suspend();
        x(&["windowactivate", "--sync", &original]);
        wait("^BdeskGone");
        assert_eq!(
            session.guest_observe(&reference).unwrap_err(),
            ("refused", "browser_target_changed")
        );
        assert_eq!(session.guest_observe(&reference).unwrap_err(), STALE);
        let report = wait("^BdeskGone");
        x(&["windowactivate", "--sync", &report, "key", "Return"]);
        wait("^BdeskAfter");
        assert!(x(&["getwindowname", &report]).starts_with("BdeskAfterClean"));
        let _ = child.kill();
        let _ = child.wait();
        return;
    }
    let peer = group.then(|| choose(child.id(), true));
    let peer = fixture::edit_both(&mut task, peer);
    let visible = wait("^BdeskChoice");
    assert!(
        !visible.lines().any(|id| id == original),
        "picker restored the target"
    );
    assert_eq!(visible.lines().count(), 2);
    // Verify which actual window received the new tab independently of the
    // provider's task list. Start with a different active window.
    x(&["windowactivate", "--sync", other]);
    let (target, server) = pages(handoff);
    // Keep a speculative connection idle while Chrome requests the actual page.
    let _idle = group.then(|| {
        std::net::TcpStream::connect(target.trim_start_matches("http://").trim_end_matches('/'))
            .unwrap()
    });
    let next = format!("{target}returned");
    let old = task.reference.clone();
    let mut active = Some(task);
    let (reply, end) = execute(
        &mut active,
        "new_tab",
        &[old.clone(), target],
        || unreachable!(),
    )
    .unwrap();
    let created = reply.unwrap();
    assert!(!end);

    if let Some(peer) = peer {
        let report = wait("^Bdesk(Pair|Failed)");
        let title = x(&["getwindowname", &report]);
        assert!(!title.starts_with("BdeskFailed"), "group changed");
        assert!(
            !title.starts_with("BdeskPairExposed"),
            "reserved sibling visible"
        );
        fixture::verify_peer(peer);
    }
    assert_ne!(created["ref"], old);
    assert_eq!(created["current"], 1);
    assert_eq!(created["placement"], "same_window");
    assert_eq!(
        execute(&mut active, "close", &[old], || unreachable!())
            .unwrap()
            .0
            .unwrap_err(),
        STALE
    );
    let mut task = active.unwrap();
    assert_eq!(
        task.observe("observe", &[]).unwrap()["title"],
        "BdeskPlaced"
    );
    assert_eq!(x(&["getactivewindow"]), other);
    assert!(!wait("^BdeskChoice").lines().any(|id| id == original));
    assert!(x(&["getwindowname", &original]).starts_with("BdeskChoice"));
    x(&["windowactivate", "--sync", &original, "key", "ctrl+Tab"]);
    assert_eq!(wait("^BdeskPlaced"), original);
    if handoff {
        let reference = task.reference.clone();
        let mut session = Private::guest(task);
        session.suspend();
        x(&["key", "ctrl+l"]);
        x(&["type", "--delay", "10", &next]);
        x(&["key", "Return"]);
        assert_eq!(wait("^BdeskReturned"), original);
        server.join().unwrap();
        let resumed = session.guest_observe(&reference).unwrap();
        assert_eq!(resumed["headings"][0], "Resumed");
        let current = resumed["ref"].as_str().unwrap();
        assert_ne!(current, reference);
        session.suspend();
        x(&["key", "ctrl+w"]);
        let start = Instant::now();
        while !x(&["getwindowname", &original]).starts_with("BdeskChoice") {
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(40));
        }
        let result = session.guest_observe(current);
        assert_eq!(result.unwrap_err(), ("refused", "browser_target_changed"));
        assert_eq!(session.guest_observe(current).unwrap_err(), STALE);
        let _ = child.kill();
        let _ = child.wait();
        return;
    }
    server.join().unwrap();
    x(&["key", "ctrl+shift+Tab"]);
    let reference = task.reference.clone();
    let (closed, end) = execute(&mut Some(task), "close", &[reference], || unreachable!()).unwrap();
    assert!(end);
    assert_eq!(closed.unwrap()["detached"], true);
    assert!(x(&["getwindowname", &original]).starts_with("BdeskChoice"));
    let _ = child.kill();
    let _ = child.wait();
}
