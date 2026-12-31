mod support;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};
#[test]
fn local_workflow() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".local/share/bdesk/recipes/demo");
    fs::create_dir_all(&dir).unwrap();
    let run = dir.join("run");
    fs::write(
        &run,
        r#"#!/bin/sh
touch ran
cat >/dev/null
echo '{"status":"ok","data":{"finished":true}}'
"#,
    )
    .unwrap();
    fs::set_permissions(&run, fs::Permissions::from_mode(0o700)).unwrap();
    let manifest = dir.join("recipe.json");
    let mut spec = json!({"api":1,"id":"demo","version":"1","description":"Simple greeting","effects":"Creates a file","arguments":{},"desktop":false});
    fs::write(&manifest, spec.to_string()).unwrap();
    fs::create_dir(dir.with_file_name("broken")).unwrap();
    let cli = |args: &[&str]| -> Value {
        let output = Command::new(support::BIN)
            .env_clear()
            .env("HOME", home.path())
            .arg("recipe")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        serde_json::from_slice(&output.stdout).unwrap()
    };
    assert_eq!(
        cli(&["list"])["data"]["recipes"].as_array().unwrap().len(),
        2
    );
    assert_eq!(cli(&["list", "GREET"])["data"]["recipes"][0]["id"], "demo");
    assert_eq!(cli(&["describe", "demo"])["data"]["ready"], false);
    assert_eq!(cli(&["run", "demo"])["code"], "recipe_disabled");
    assert_eq!(cli(&["enable", "demo"])["data"]["enabled"], true);
    assert!(!dir.join("ran").exists());
    assert_eq!(cli(&["run", "demo"])["data"]["finished"], true);
    spec["requires"] = json!({"chat":["send"]});
    fs::write(&manifest, spec.to_string()).unwrap();
    assert_eq!(
        cli(&["describe", "demo"])["data"]["missing"],
        json!(["chat.send"])
    );
    assert_eq!(cli(&["run", "demo"])["code"], "recipe_dependencies");
    assert_eq!(cli(&["disable", "demo"])["data"]["enabled"], false);
    assert_ne!(cli(&["describe", "../demo"])["status"], "verified");
}

#[test]
fn recipe_timeout_includes_nested_plugin_helpers() {
    nested_deadline(false);
    nested_deadline(true);
}
fn nested_deadline(inner: bool) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join(".local/share/bdesk");
    let cli = |args: &[&str]| -> Value {
        let o = Command::new(support::BIN)
            .env_clear()
            .env("HOME", temp.path())
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let plugin = root.join("plugins/demo");
    let recipe = root.join("recipes/demo");
    for dir in [&plugin, &recipe] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(plugin.join("plugin.json"),json!({"api":1,"id":"demo","version":"1","timeout_seconds":if inner{1}else{6},"executable":"run","commands":{"test":{"description":"test","arguments":{}}}}).to_string()).unwrap();
    fs::write(recipe.join("recipe.json"),json!({"api":1,"id":"demo","version":"1","description":"Slow test","effects":"fixture","desktop":false,"timeout_seconds":if inner{6}else{1},"requires":{"demo":["test"]},"arguments":{}}).to_string()).unwrap();
    fs::write(
        plugin.join("run"),
        "#!/bin/sh\ncat >/dev/null\ntouch started\n(sleep 1.4; touch escaped) & wait\n",
    )
    .unwrap();
    fs::write(
        recipe.join("run"),
        if inner {
            r#"#!/bin/sh
cat >/dev/null
"$BDESK_BIN" plugin demo test >/dev/null
sleep .7
echo '{"status":"ok","data":true}'
"#
        } else {
            "#!/bin/sh\ncat >/dev/null\n\"$BDESK_BIN\" plugin demo test\n"
        },
    )
    .unwrap();
    for dir in [&plugin, &recipe] {
        fs::set_permissions(dir.join("run"), fs::Permissions::from_mode(0o700)).unwrap();
    }
    assert_eq!(cli(&["recipe", "enable", "demo"])["status"], "verified");
    assert_eq!(cli(&["recipe", "describe", "demo"])["data"]["ready"], false);
    assert_eq!(cli(&["plugin", "enable", "demo"])["status"], "verified");
    let output = cli(&["recipe", "run", "demo"]);
    if inner {
        assert_eq!(output["status"], "verified");
    } else {
        assert_eq!(output["code"], "plugin_timeout");
    }
    assert!(plugin.join("started").exists());
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert!(!plugin.join("escaped").exists());
}

#[test]
fn recipe_children_cannot_accidentally_select_another_desktop() {
    for (desktop, args) in [
        ("agent", vec!["browser", "windows"]),
        ("human", vec!["private", "status"]),
        ("none", vec!["personal", "status"]),
        ("agent", vec!["private", "checkout"]),
    ] {
        let o = Command::new(support::BIN)
            .env_clear()
            .env("BDESK_RECIPE", desktop)
            .args(args)
            .output()
            .unwrap();
        let answer: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(answer["code"], "recipe_target_mismatch");
    }
}

#[test]
fn cancelling_the_cli_ends_its_workflow() {
    use rustix::process::{Pid, Signal, kill_process};
    let h = tempfile::tempdir().unwrap();
    let dir = h.path().join(".local/share/bdesk/recipes/demo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("recipe.json"),json!({"api":1,"id":"demo","version":"1","description":"Cancel","effects":"fixture","desktop":false,"arguments":{}}).to_string()).unwrap();
    fs::write(
        dir.join("run"),
        "#!/bin/sh\ncat >/dev/null\ntouch started\nsleep .5; touch escaped\n",
    )
    .unwrap();
    fs::set_permissions(dir.join("run"), fs::Permissions::from_mode(0o700)).unwrap();
    let cli = || {
        let mut c = Command::new(support::BIN);
        c.env_clear()
            .env("HOME", h.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        c
    };
    assert!(
        cli()
            .args(["recipe", "enable", "demo"])
            .status()
            .unwrap()
            .success()
    );
    let mut child = cli().args(["recipe", "run", "demo"]).spawn().unwrap();
    for _ in 0..100 {
        if dir.join("started").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(dir.join("started").exists());
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    assert!(!child.wait().unwrap().success());
    std::thread::sleep(std::time::Duration::from_millis(650));
    assert!(!dir.join("escaped").exists());
}
