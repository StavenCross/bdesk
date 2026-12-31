//! A disposable profile, two fresh desktops and a synthetic page. Never sign in.
use super::*;

#[test]
#[ignore = "requires unlocked login secret service and disposable X servers"]
fn chrome_native_restart() {
    let home = tempfile::tempdir().unwrap();
    let prefix = PathBuf::from(env::var_os("BDESK_TEST_PREFIX").unwrap());
    let profile = private_root(home.path()).unwrap();
    let page = home.path().join("fixture.html");
    fs::write(
        &page,
        r#"<title>Loading</title><script>
    document.title=localStorage.getItem("visits")==="1"?"Second":"First";
    localStorage.setItem("visits","1");
    </script>"#,
    )
    .unwrap();
    for expected in ["First", "Second"] {
        let mut ws = Workspace::start(&prefix).unwrap();
        let provider = ws.browser_command();
        let bus = provider
            .get_envs()
            .find(|(k, _)| *k == "DBUS_SESSION_BUS_ADDRESS")
            .and_then(|(_, v)| v);
        assert!(
            bus == Some(std::ffi::OsStr::new(&ws.bus)),
            "provider must use isolated workspace bus"
        );
        let denied = ("refused", "stopped");
        assert_eq!(
            ws.launch_chrome(&profile, || Err::<(), _>(denied), page.to_str().unwrap()),
            Err(denied)
        );
        assert!(
            fs::symlink_metadata(profile.join("SingletonLock"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        );
        assert!(ws.chrome.is_none());
        // Only terminate our disposable proxy. The next explicit start should recover.
        let proxy = ws.secret_proxy.unwrap();
        let child = ws.children.0.iter_mut().find(|c| c.id() == proxy).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        let pid = ws
            .launch_chrome(&profile, || Ok(()), page.to_str().unwrap())
            .unwrap();
        assert_ne!(ws.secret_proxy, Some(proxy));
        // Simulate the second Chrome launch winning singleton arbitration
        // after the prior managed browser has exited.
        let idx = ws.children.0.iter().position(|c| c.id() == pid).unwrap();
        ws.forwards.0.push(ws.children.0.remove(idx));
        ws.chrome = None;
        assert_eq!(
            ws.launch_chrome(&profile, || Ok(()), "about:blank")
                .unwrap(),
            pid
        );
        wait(
            || {
                let id = bdesk::directed::Window::focused(&ws.x, pid).ok()?.id();
                let name =
                    ws.x.intern_atom(false, b"_NET_WM_NAME")
                        .ok()?
                        .reply()
                        .ok()?
                        .atom;
                let title =
                    ws.x.get_property(
                        false,
                        id,
                        name,
                        x11rb::protocol::xproto::AtomEnum::ANY,
                        0,
                        8,
                    )
                    .ok()?
                    .reply()
                    .ok()?;
                title.value.starts_with(expected.as_bytes()).then_some(())
            },
            "synthetic_title",
        )
        .unwrap();
        super::super::compatibility::chord(&ws, &[37, 25]); // Ctrl+W on private Xvfb
        wait(
            || {
                fs::symlink_metadata(profile.join("SingletonLock"))
                    .is_err()
                    .then_some(())
            },
            "close",
        )
        .unwrap();
    }
}
