use super::*;
#[test]
fn flatpak_must_have_one_installed_ref() {
    let rows = "org.example.App/x86_64/stable\norg.example.AppBeta/x86_64/beta";
    assert_eq!(
        unique_ref("org.example.App", rows).unwrap(),
        "org.example.App/x86_64/stable"
    );
    assert!(
        unique_ref(
            "org.example.App",
            &format!("{rows}\norg.example.App/x86_64/beta")
        )
        .is_err()
    );
    assert!(unique_ref("org.example.Other", rows).is_err());
}

#[test]
#[ignore = "requires the KCalc Flatpak and disposable private display"]
fn private_flatpak_window_and_accessibility_proxy() {
    let mut state = DesktopState::start(Target::Private).unwrap();
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "launcher").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let mut call = |op: &str, arg: &str| state.app(&who, &seat, &proof, (op, arg, ""), || true);
    let launched = call("launch", "org.kde.kcalc").unwrap();
    let id = launched["app"].as_str().expect("KCalc window");
    let controls = call("controls", id).unwrap();
    let rows = controls["controls"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|c| c["role"] == "button" && c["enabled"] == true)
    );
    let reference = rows
        .iter()
        .find(|c| c["role"] == "button" && c["name"] == "Seven")
        .unwrap()["ref"]
        .as_str()
        .unwrap();
    call("press", reference).unwrap();
    assert!(call("press", reference).is_err());
    let app = state.apps.iter().find(|a| a.id == id).unwrap();
    let peer = state.app_peer(&who, app.pid).unwrap();
    assert_ne!(app.pid, peer);
    assert!(
        state
            .desktop
            .registered_peer(app.pid, std::process::id())
            .is_err()
    );
}

#[test]
fn interrupted_launch_preserves_dispatch_receipt() {
    let result = dispatched("stale_checkout");
    assert_eq!(result["state"], "dispatched");
    assert_eq!(result["code"], "stale_checkout");
    assert!(result.get("app").is_none());
}

#[test]
fn workspace_entry_preserves_launcher_identity() {
    let entry = "[Desktop Entry]\nExec=example\nDBusActivatable = true\n[Desktop Action X]\nDBusActivatable=true\n";
    assert_eq!(
        workspace_entry(entry).unwrap(),
        "[Desktop Entry]\nExec=example\n[Desktop Action X]\nDBusActivatable=true"
    );
    assert!(workspace_entry(&entry.replace("example", "example %k")).is_none());
    assert!(
        workspace_entry("[Desktop Entry]\nExec=example\n[Other]\nDBusActivatable=true").is_none()
    );
}

#[test]
fn splash_is_not_a_ready_window() {
    assert_eq!(
        launch_timeout(true, "window_not_observed")["code"],
        "splash_only"
    );
    assert_eq!(
        launch_timeout(false, "window_not_observed")["code"],
        "window_not_observed"
    );
    assert_eq!(
        launch_timeout(true, "stale_checkout")["code"],
        "stale_checkout"
    );
    assert!(
        launch_timeout(true, "window_not_observed")
            .get("app")
            .is_none()
    );
}
