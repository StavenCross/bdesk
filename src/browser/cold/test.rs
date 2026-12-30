use super::*;

#[test]
fn exited_local_chrome_leaves_recovery_to_chrome() {
    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
    for (name, expected) in [
        (format!("{}-4294967295", host.trim()), Ok(None)),
        (format!("{}-0", host.trim()), Err(MISSING)),
        (
            format!("{}-{}", host.trim(), std::process::id()),
            Err(MISSING),
        ),
        ("different.invalid-4294967295".to_owned(), Err(MISSING)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("SingletonLock");
        std::os::unix::fs::symlink(&name, &path).unwrap();
        assert_eq!(running(dir.path()), expected);
        assert_eq!(fs::read_link(path).unwrap(), PathBuf::from(name));
    }
}

#[test]
fn ambiguous_profile_is_not_an_invitation_to_launch() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(running(dir.path()), Ok(None));
    std::os::unix::fs::symlink("wrong-0", dir.path().join("SingletonLock")).unwrap();
    assert_eq!(running(dir.path()), Err(MISSING));
}
#[test]
fn ordinary_start_leaves_display_backend_and_class_to_chrome() {
    let launcher = launcher();
    let args = launcher
        .get_args()
        .skip_while(|arg| *arg != "/usr/bin/google-chrome-stable")
        .collect::<Vec<_>>();
    assert_eq!(
        args,
        [
            "/usr/bin/google-chrome-stable",
            "--profile-directory=Default",
            "about:blank"
        ]
    );
}

#[test]
#[ignore = "requires a disposable user unit with Xvfb and Chrome"]
fn concurrent_personal_start() {
    let lab = tempfile::Builder::new()
        .prefix("bdesk-start-")
        .tempdir_in(env::var_os("XDG_RUNTIME_DIR").unwrap())
        .unwrap();
    let root = lab.path().join("profile");
    assert_eq!(
        ensure(&root, || Err(MISSING), || panic!("missing prerequisites")),
        Err(MISSING)
    );
    fs::create_dir(&root).unwrap();
    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap();
    std::os::unix::fs::symlink(
        format!("{}-4194305", host.trim()),
        root.join("SingletonLock"),
    )
    .unwrap();
    let starts = std::sync::atomic::AtomicUsize::new(0);
    let start = || {
        ensure(
            &root,
            || Ok(()),
            || {
                starts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // Xvfb and Chrome both live in the disposable unit and inherit no session state.
                let _guest = Command::new("/usr/bin/xvfb-run")
                    .env_clear()
                    .env("HOME", lab.path())
                    .env("XDG_RUNTIME_DIR", lab.path())
                    .env("PATH", "/usr/bin:/bin")
                    .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent-fixture")
                    .args(["-a", "/usr/bin/google-chrome-stable", PROFILE_ARGUMENT])
                    .arg(format!("--user-data-dir={}", root.display()))
                    .args([
                        "--no-first-run",
                        "--no-default-browser-check",
                        "--disable-background-networking",
                        "about:blank",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|_| MISSING)?;
                Ok(())
            },
        )
    };
    let (a, b) = thread::scope(|s| {
        let other = s.spawn(start);
        (start(), other.join().unwrap())
    });
    assert_eq!(a.unwrap(), b.unwrap());
    assert_eq!(starts.into_inner(), 1);
}
