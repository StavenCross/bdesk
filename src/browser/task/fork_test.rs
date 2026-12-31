#[path = "interface_test.rs"]
mod interface_test;
#[path = "native_test.rs"]
mod native_test;
#[path = "optional_test.rs"]
mod optional_test;
// Synthetic enrollment only. A disposable profile and extension copy share a fresh fixture value.
use super::*;
#[test]
#[ignore = "isolated Chrome for Testing and the staged Bdesk provider"]
fn exact_fork() {
    let (command, _desktop) = crate::workspace::isolated_commands();
    let chrome = env::var("BDESK_CHROME_FOR_TESTING").unwrap();
    let provider = PathBuf::from(env::var_os("BDESK_FORK_PROVIDER").unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let ext = scratch.path().join("extension");
    assert!(
        Command::new("cp")
            .arg("-R")
            .arg(provider.join("extension"))
            .arg(&ext)
            .status()
            .unwrap()
            .success()
    );
    let pairing = nonce().unwrap();
    fs::write(ext.join("fixture.html"), "<script src=fixture.js></script>").unwrap();
    fs::write(
        ext.join("fixture.js"),
        format!("localStorage.setItem('auth-token','{pairing}'); document.title='FixtureReady'"),
    )
    .unwrap();
    fs::write(ext.join("popup.html"), "<script src=popup.js></script>").unwrap();
    fs::write(ext.join("popup.js"),r#"
    (async()=>{
        const opener=(await chrome.tabs.query({})).find(t=>t.title==="BdeskFirst");
        const child=await chrome.tabs.create({windowId:opener.windowId,openerTabId:opener.id,active:false,url:"about:blank"});
        await chrome.windows.create({tabId:child.id,type:"popup",width:420,height:300});
        document.title="PopupReady";
    })();"#).unwrap();
    let ext = ext.to_str().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    // Match a user installing an unpacked build. Chrome for Testing loads it
    // at startup even without developer mode, then disables it on reload.
    fs::create_dir(root.join("Default")).unwrap();
    fs::write(
        root.join("Default/Preferences"),
        r#"{"extensions":{"ui":{"developer_mode":true}}}"#,
    )
    .unwrap();
    let url = "data:text/html,%3Ctitle%3EBdeskChoice%3C/title%3E%3Cinput%20aria-label=Original%20oninput=%22document.title=this.value%22%3E%3Cselect%20aria-label=Color%3E%3Coption%3Ered%3C/option%3E%3Coption%3Eblue%3C/option%3E%3C/select%3E%3Cbutton%20onclick=%22document.title=document.querySelector('input').value%2B'-'%2Bdocument.querySelector('select').value%22%3EApply%3C/button%3E";
    let launch = || {
        let mut cmd = command(&chrome);
        cmd.args([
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
        .arg("--new-window")
        .arg(url);
        cmd
    };
    let x = |args: &[&str]| {
        let result = command("/usr/bin/timeout")
            .args(["7", "/usr/bin/xdotool"])
            .args(args)
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(result.status.success(), "fixture command {:?}", args);
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let wait = |name: &str| x(&["search", "--onlyvisible", "--sync", "--name", name]);
    let mut child = launch().spawn().unwrap();
    let original = wait("^BdeskChoice");
    for _ in 0..2 {
        assert!(
            command(&chrome)
                .arg(format!("--user-data-dir={}", root.display()))
                .args(["--ozone-platform=x11", "--new-window"])
                .arg(url)
                .status()
                .unwrap()
                .success()
        );
    }
    let now = Instant::now();
    while wait("^BdeskChoice").lines().count() != 3 {
        assert!(now.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(60));
    }
    x(&["windowminimize", "--sync", &original]);
    let id = include_str!("../../../extension/id").trim();
    assert!(
        command(&chrome)
            .arg(format!("--user-data-dir={}", root.display()))
            .arg(format!("chrome-extension://{id}/fixture.html"))
            .status()
            .unwrap()
            .success()
    );
    let ready = wait("^FixtureReady");
    x(&["windowactivate", "--sync", &ready, "key", "ctrl+w"]);
    let connect = |op: &str, args: &[String]| {
        let mut node = command("/usr/bin/node");
        node.arg(provider.join("node_modules/@playwright/mcp/cli.js"))
            .args(["--executable-path", &chrome, "--user-data-dir"])
            .arg(root)
            .env("PLAYWRIGHT_MCP_EXTENSION_TOKEN", &pairing);
        discovery::configure(&mut node, op, args)?;
        let lifetime = crate::browser::profile::browser_lifetime(root.to_owned(), child.id());
        Client::personal(false, (node, lifetime), true)
    };
    let list = || discovery::request(connect("windows", &[]).unwrap(), "windows").unwrap();
    let reload = || {
        let (reply, end) = execute(&mut None, "reload_extension", &[], || {
            connect("reload_extension", &[])
        })
        .unwrap();
        assert!(end);
        reply
    };
    let inventory = list();
    assert!(
        inventory["extension_build"]
            .as_str()
            .unwrap()
            .starts_with("bdesk-")
    );
    let tabs = inventory["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), 3);
    assert!(
        tabs.iter()
            .all(|t| t["index"] == 0 && t.get("active").is_none())
    );
    assert!(tabs.iter().all(|t| t["title"] == "BdeskChoice"));
    let target = |minimized| {
        tabs.iter()
            .find(|t| (t["state"] == "minimized") == minimized)
            .unwrap()["target"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let attach = |target: String| {
        let args = [target];
        let mut t = None;
        let (reply, _) = execute(&mut t, "select", &args, || connect("select", &args)).unwrap();
        reply.map(|_| t.unwrap())
    };
    let first = attach(target(true)).unwrap();
    assert_eq!(reload().unwrap_err().1, "browser_busy");
    // A second caller cannot claim the same page or a handle from another worker.
    assert!(attach(target(true)).is_err());
    let stale = format!(
        "00000000000000000000000000000000.{}",
        target(false).split_once('.').unwrap().1
    );
    assert!(attach(stale).is_err());
    assert_eq!(list()["tabs"].as_array().unwrap().len(), 2);
    let mut peer = attach(target(false)).unwrap();
    let reference = first.reference.clone();
    let mut holder = Some(first);
    assert_eq!(
        disconnect::abandon(&mut holder, "call", &[&reference, "browser_snapshot", "{}"]),
        Ok(false)
    );
    let mut first = interface_test::interfaces(holder.unwrap());
    let files = optional_test::optional(&mut first, &mut peer);
    native_test::interact(&mut first);
    first = native_test::recover(first);
    for (task, value) in [(&mut first, "BdeskFirst"), (&mut peer, "BdeskPeer")] {
        let fields = task.fields().unwrap();
        assert_eq!(fields["fields"][0]["label"], "Original");
        task.fill(fields["fields"][0]["field"].as_str().unwrap(), value)
            .unwrap();
    }
    wait("^BdeskPeer");
    let t = Instant::now();
    while !x(&["getwindowname", &original]).starts_with("BdeskFirst") {
        assert!(t.elapsed() < Duration::from_secs(4));
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(wait("^BdeskChoice").lines().count(), 1);
    assert!(
        String::from_utf8(
            command("/usr/bin/xprop")
                .args(["-id", &original, "_NET_WM_STATE"])
                .stdout(Stdio::piped())
                .output()
                .unwrap()
                .stdout
        )
        .unwrap()
        .contains("HIDDEN")
    );
    assert!(
        !command("/usr/bin/xdotool")
            .args(["search", "--name", "^Connect to Playwright"])
            .status()
            .unwrap()
            .success()
    );
    // A child popup is also claimed by Playwright, but must not receive the sibling.
    assert!(
        command(&chrome)
            .arg(format!("--user-data-dir={}", root.display()))
            .arg(format!("chrome-extension://{id}/popup.html"))
            .status()
            .unwrap()
            .success()
    );
    wait("^PopupReady");
    let popup = wait("^about:blank|^Untitled");
    assert_ne!(popup, original);
    let (address, server) = super::picker::fixture::pages(true);
    assert_eq!(first.new_tab(&address).unwrap()["placement"], "same_window");
    let reference = first.reference.clone();
    optional_test::diagnostics(&mut first);
    let mut human = Private::guest(first);
    human.suspend();
    x(&["windowactivate", "--sync", &original, "key", "ctrl+Tab"]);
    assert_eq!(wait("^BdeskPlaced"), original);
    x(&["key", "ctrl+l"]);
    x(&["type", "--delay", "10", &format!("{address}returned")]);
    x(&["key", "Return"]);
    assert_eq!(wait("^BdeskReturned"), original);
    server.join().unwrap();
    let resumed = human.guest_observe(&reference).unwrap();
    assert_eq!(resumed["headings"][0], "Resumed");
    let fresh = resumed["ref"].as_str().unwrap();
    assert_ne!(fresh, reference);
    human.suspend();
    x(&["key", "ctrl+w"]);
    wait("^BdeskFirst");
    assert_eq!(
        human.guest_observe(fresh).unwrap_err().1,
        "browser_target_changed"
    );
    assert_eq!(human.guest_observe(fresh).unwrap_err(), STALE);
    {
        let task = peer;
        let r = task.reference.clone();
        let (reply, end) = execute(&mut Some(task), "close", &[r], || unreachable!()).unwrap();
        assert!(end && reply.unwrap()["detached"] == true);
    }
    x(&["windowactivate", "--sync", &popup, "key", "ctrl+w"]);
    assert_eq!(list()["tabs"].as_array().unwrap().len(), 3);
    // A real runtime reload must read a changed manifest, preserve pairing
    // and owner tabs, and invalidate handles from the old worker.
    for file in files {
        assert!(fs::metadata(&file).unwrap().len() > 0);
        fs::remove_file(file).unwrap();
    }
    let path = std::path::Path::new(ext).join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["version_name"] = json!("updated-fixture");
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert_eq!(reload().unwrap()["reload"], "requested");
    thread::sleep(Duration::from_secs(1));
    let after = list();
    assert_eq!(after["extension_build"], "updated-fixture");
    assert_eq!(after["tabs"].as_array().unwrap().len(), 3);
    let updated = after["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tab| tab["title"] == "BdeskFirst")
        .unwrap();
    assert_ne!(updated["target"], target(true));
    assert!(attach(target(true)).is_err());
    drop(attach(updated["target"].as_str().unwrap().to_owned()).unwrap());
    assert_eq!(wait("^BdeskFirst"), original);
    let _ = child.kill();
    let _ = child.wait();
}
