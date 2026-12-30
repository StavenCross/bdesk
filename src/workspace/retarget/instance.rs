use super::*;

#[test]
#[ignore = "disposable KDE application"]
fn single_instance_launch() {
    let seat = Seat::default();
    let who = Session::new("codex", "fixture", "single").unwrap();
    let proof = seat
        .get()
        .unwrap()
        .control
        .checkout(&who, Instant::now())
        .unwrap();
    let mut state = DesktopState::start(super::super::backend::Target::Private).unwrap();
    let mut app = |op: &str, arg: &str| state.dispatch(&who, &seat, &proof, "app", op, arg);
    let first = app("launch", "org.kde.plasma.emojier").unwrap();
    let id = first["app"].as_str().unwrap();
    wait(
        || (app("list", "owned").ok()?["apps"][0]["state"] == "focused").then_some(()),
        "first_window",
    )
    .unwrap();
    let second = app("launch", "org.kde.plasma.emojier").unwrap();
    let target = second["app"].as_str().unwrap();
    let result = app("controls", target);
    let list = app("list", "owned").unwrap();
    assert_eq!(list["apps"].as_array().unwrap().len(), 1);
    assert_eq!(list["apps"][0]["app"], id);
    assert_eq!(result.unwrap_err().1, "application_unavailable");
}
