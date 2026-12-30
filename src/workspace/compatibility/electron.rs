use super::*;
#[test]
#[ignore = "requires a local Electron binary and disposable private display"]
fn embedded_document_actions() {
    use crate::workspace::backend::{Backend, Target};
    let (Backend::Private(mut ws), _bus, desktop) = Backend::start(Target::Private).unwrap() else {
        unreachable!()
    };
    let file = ws.dir.path().join("app.cjs");
    fs::write(&file, r#"const {app,BrowserWindow}=require("electron");
app.whenReady().then(()=>{
 global.win=new BrowserWindow({width:520,height:350});
 win.loadURL("data:text/html,"+encodeURIComponent('<title>Sample</title><button onclick="this.textContent=123">Count</button><span>Ready</span><input type=password aria-label="Secret">'));
});"#).unwrap();
    let mut command = ws.command(std::env::var_os("BDESK_TEST_ELECTRON").unwrap());
    crate::workspace::agent::electron(&mut command);
    command.arg(file);
    let pid = ws.spawn(command).unwrap();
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
    let label = controls.iter().find(|c| c.name == "Ready").unwrap();
    assert_eq!(desktop.read_entry(pid, label, "").unwrap()["text"], "Ready");
    let button = controls.iter().find(|c| c.name == "Count").unwrap();
    desktop.press(pid, button, || Ok(())).unwrap();
    wait(
        || scan().ok()?.into_iter().find(|c| c.name == "123"),
        "effect",
    )
    .unwrap();
}
