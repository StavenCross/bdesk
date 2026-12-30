//! Plasma fetches this layout on demand. Never launch a service to paint a menu.
use crate::workspace::service::{self, Target};
use std::{collections::HashMap, env, fs, io::Write, path::PathBuf};
use zbus::{fdo, zvariant::Value};
type Props = HashMap<&'static str, Value<'static>>;
type Layout = (i32, Props, Vec<Value<'static>>);
const ENTRY: &str = include_str!("../../packaging/bdesk-tray.desktop");
fn startup() -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .filter(|p| p.is_absolute())
        .map(|p| p.join("autostart/bdesk-tray.desktop"))
}
fn enabled() -> Option<bool> {
    match fs::read_to_string(startup()?) {
        Ok(s) if s == ENTRY => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        _ => None,
    }
}
fn toggle() -> std::io::Result<()> {
    let path = startup().ok_or_else(|| std::io::Error::other("No configuration directory"))?;
    match enabled() {
        Some(true) => fs::remove_file(path),
        Some(false) => {
            let parent = path.parent().unwrap();
            fs::create_dir_all(parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(ENTRY.as_bytes())?;
            file.persist_noclobber(path)?;
            Ok(())
        }
        None => Err(std::io::Error::other("Managed externally")),
    }
}
fn stopped(target: Target) -> Option<bool> {
    let data = service::call(target, &["status"]).ok()?;
    Some(data["data"]["control"]["owner"].as_str()? == "stopped")
}
fn item(id: i32, label: &'static str, available: bool, checked: Option<bool>) -> Value<'static> {
    let mut props = Props::from([("label", label.into()), ("enabled", available.into())]);
    if let Some(on) = checked {
        props.insert("toggle-type", "checkmark".into());
        props.insert("toggle-state", i32::from(on).into());
    }
    (id, props, Vec::<Value<'static>>::new()).into()
}
pub(super) struct Menu;
#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    fn about_to_show(&self, _id: i32) -> bool {
        true
    }
    fn get_layout(&self, _parent: i32, _depth: i32, _names: Vec<String>) -> (u32, Layout) {
        let mut items = vec![
            item(1, "Show preview", true, None),
            item(2, "Open full viewer", true, None),
        ];
        for (base, target, play, stop) in [
            (
                3,
                Target::Private,
                "Agent Desktop — Play",
                "Agent Desktop — Stop",
            ),
            (
                5,
                Target::Personal,
                "Personal Desktop — Play",
                "Personal Desktop — Stop",
            ),
        ] {
            let paused = stopped(target);
            items.push(item(base, play, paused == Some(true), paused.map(|s| !s)));
            items.push(item(base + 1, stop, paused == Some(false), paused));
        }
        let login = enabled();
        items.push(item(7, "Start at login", login.is_some(), login));
        items.push(item(8, "Quit Bdesk tray", true, None));
        (
            1,
            (
                0,
                Props::from([("children-display", "submenu".into())]),
                items,
            ),
        )
    }
    fn event(&self, id: i32, event: &str, _data: Value<'_>, _timestamp: u32) -> fdo::Result<()> {
        if event != "clicked" {
            return Ok(());
        }
        let failed = || fdo::Error::Failed("Bdesk action unavailable".into());
        match id {
            1 => super::launch("preview"),
            2 => super::launch("full"),
            3..=6 => {
                let target = if id < 5 {
                    Target::Private
                } else {
                    Target::Personal
                };
                let op = if id % 2 == 0 { "stop" } else { "play" };
                service::call(target, &[op])
                    .and_then(|value| {
                        if value["status"] == "verified" {
                            Ok(())
                        } else {
                            Err(("unavailable", "operator"))
                        }
                    })
                    .map_err(|_| failed())
            }
            7 => toggle().map_err(|_| failed()),
            8 => std::process::exit(0),
            _ => Err(failed()),
        }
    }
}
