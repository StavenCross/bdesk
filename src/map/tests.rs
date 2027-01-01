use super::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
const APP: &str = "org.example.Draw";
fn row(name: &str) -> Item {
    Item {
        surface: "window".into(),
        parent: "menu bar".into(),
        role: "menu item".into(),
        label: Some(name.into()),
        locale: "en".into(),
        day: 1,
        actions: vec![],
        shortcut: None,
        ancestors: vec![],
    }
}
#[test]
fn merge_partial_pages_and_restart_without_retaining_ui_content() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    store::learn(&p, APP, &[row("File"), row("View")]).unwrap();
    let mut moved = row("View");
    moved.surface = "dialog".into();
    store::learn(&p, APP, &[row("View"), moved]).unwrap();
    let data = store::read(&p, APP).unwrap();
    assert_eq!(data.items.len(), 3);
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let path = store::path(&p, APP).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let before = fs::read(&path).unwrap();
    store::request(&p, Request::Disable {}).unwrap();
    store::learn(&p, APP, &[row("Edit")]).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(
        store::request(
            &p,
            Request::Info {
                full: false,
                id: APP.into(),
                offset: 0
            }
        )
        .is_err()
    );
    store::request(&p, Request::ClearAll {}).unwrap();
    assert!(!path.exists());
}
#[test]
fn unreadable_data_is_never_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    let file = store::path(&p, APP).unwrap();
    fs::write(&file, "broken").unwrap();
    assert!(store::learn(&p, APP, &[row("View")]).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"broken");
    fs::remove_file(&file).unwrap();
    symlink(tmp.path().join("outside"), &file).unwrap();
    assert!(store::learn(&p, APP, &[row("View")]).is_err());
    assert!(!tmp.path().join("outside").exists());
    assert!(store::path(&p, "../outside").is_err());
}
#[test]
fn labels_follow_control_semantics_instead_of_a_dictionary() {
    for (role, label) in [
        ("tab", "Export"),
        ("menu item", "Drucken…"),
        ("button", "Invented command"),
        ("toggle", "#ocean"),
        ("radio", "Deck — Upper"),
    ] {
        assert!(project::allowed(role, label));
    }
    for role in [
        "entry",
        "text",
        "label",
        "password",
        "list item",
        "table cell",
        "combo box",
        "spin button",
    ] {
        assert!(!project::allowed(role, "Sensitive value"));
    }
    for name in [
        "",
        "  ",
        "first\nsecond",
        "a\tb",
        "a\u{2028}b",
        "b\u{2029}c",
        &"x".repeat(161),
    ] {
        assert!(!project::allowed("button", name));
    }
}

#[test]
fn observed_shortcut_stays_with_its_command_across_plain_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    let mut item = row("Enlarge");
    item.shortcut = Some("Ctrl++".into());
    store::learn(&p, APP, &[item.clone()]).unwrap();
    store::learn(&p, APP, &[row("Enlarge"), row("Other")]).unwrap();
    let m = store::read(&p, APP).unwrap();
    assert_eq!(m.items[0], item);
    assert!(m.items[1].shortcut.is_none());
    item.label = None;
    assert!(!project::valid(&item));
    let details = json!({"shortcut":"Ctrl+N","description":"do not copy"});
    assert_eq!(project::shortcut(0, Some(&details)), Some("Ctrl+N".into()));
    assert_eq!(project::shortcut(1, Some(&details)), None);
}

#[test]
fn paging_search_and_concurrent_writes_preserve_unrelated_items() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    let mut first = row("View");
    first.locale = "fr".into();
    let _lock = fs::File::open(&p).unwrap();
    _lock.try_lock().unwrap();
    assert_eq!(
        store::learn(&p, APP, &[first.clone()]),
        Err(("unavailable", "map_busy"))
    );
    drop(_lock);
    // Retry only lock contention, including during fixture setup on busy hosts.
    let learn = |item: Item| {
        let start = std::time::Instant::now();
        loop {
            match store::learn(&p, APP, std::slice::from_ref(&item)) {
                Err(("unavailable", "map_busy")) if start.elapsed().as_secs() < 2 => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                result => return result.unwrap(),
            }
        }
    };
    std::thread::scope(|scope| {
        for key in ["File", "View", "View", "Edit"] {
            scope.spawn(move || learn(row(key)));
        }
    });
    assert_eq!(store::read(&p, APP).unwrap().items.len(), 3);
    for language in b'a'..=b'm' {
        first.locale = format!("{}a", language as char);
        learn(first.clone());
    }
    let page = |offset| {
        store::request(
            &p,
            Request::Branch {
                id: APP.into(),
                query: "MENU BAR".into(),
                offset,
            },
        )
        .unwrap()
    };
    let n = page(0)["next_offset"].as_u64().unwrap() as usize;
    assert!(n <= 12 && page(0).to_string().len() <= 2048);
    assert_eq!(page(n)["items"].as_array().unwrap().len() + n, 16);
    let hit = store::request(
        &p,
        Request::Search {
            id: APP.into(),
            query: "edi".into(),
            offset: 0,
        },
    )
    .unwrap();
    assert_eq!(hit["items"].as_array().unwrap().len(), 1);
    assert_eq!(hit["items"][0]["label"], "Edit");
    assert!(hit["items"][0].get("ref").is_none());
}
#[test]
fn reject_oversize_and_unknown_schema_without_replacing_them() {
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    let f = store::path(&p, APP).unwrap();
    for content in [
        vec![b' '; 1024 * 1024 + 1],
        br#"{"version":2,"items":[],"full":false}"#.to_vec(),
    ] {
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(&content).unwrap();
        let blob = gz.finish().unwrap();
        fs::write(&f, &blob).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(store::learn(&p, APP, &[row("Edit")]).is_err());
        assert_eq!(fs::read(&f).unwrap(), blob);
    }
    fs::write(p.join("notes.json.gz"), "other").unwrap();
    symlink(&f, p.join("link.bdesk-map.json.gz")).unwrap();
    let result = store::request(&p, Request::ClearAll {}).unwrap();
    assert_eq!(result["failed"], 1);
    assert!(p.join("notes.json.gz").exists());
}
#[test]
fn clear_includes_abandoned_staging_files_only() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    store::learn(&p, APP, &[row("View")]).unwrap();
    store::request(&p, Request::Disable {}).unwrap();
    let staged = p.join("org.example.Draw.bdesk-map.pending");
    fs::rename(store::path(&p, APP).unwrap(), &staged).unwrap();
    let other = p.join("other.pending");
    fs::write(&other, "other").unwrap();
    let link = p.join("org.example.Link.bdesk-map.pending");
    symlink(&other, &link).unwrap();
    let data = store::request(&p, Request::ClearAll {}).unwrap();
    assert_eq!(data["failed"], 1);
    assert!(!staged.exists());
    assert!(link.is_symlink() && other.exists());
}
#[test]
fn inspection_never_assigns_actions_to_neighbors() {
    let details = json!({"advertised":["Show Menu","SYNTHETIC_SECRET"]});
    assert_eq!(project::actions(0, Some(&details)), ["show menu"]);
    assert!(project::actions(1, Some(&details)).is_empty());
}

#[test]
fn keep_duplicate_labels_in_distinct_observed_branches() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("maps");
    let mut x = row("Apply");
    x.ancestors = vec!["File".into(), "Export".into()];
    let mut y = x.clone();
    y.ancestors[1] = "Print".into();
    store::learn(&p, APP, &[x, y]).unwrap();
    let r = store::request(
        &p,
        Request::Info {
            id: APP.into(),
            offset: 0,
            full: false,
        },
    )
    .unwrap();
    assert_eq!(r["count"], 2);
    assert_eq!(r["items"][0]["ancestors"], json!(["File", "Export"]));
    assert_eq!(r["items"][1]["ancestors"], json!(["File", "Print"]));
    let b = store::request(
        &p,
        Request::Branch {
            id: APP.into(),
            query: "export".into(),
            offset: 0,
        },
    )
    .unwrap();
    assert_eq!(b["items"].as_array().unwrap().len(), 1);
}
#[test]
fn existing_directory_without_enable_marker_keeps_opt_out() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("maps");
    fs::create_dir(&p).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
    store::learn(&p, APP, &[row("Help")]).unwrap();
    assert!(!store::enabled(&p) && !store::exists(&p, APP));
}

#[test]
fn disabled_stays_disabled_after_linked_backup_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("maps");
    store::request(&p, Request::Enable {}).unwrap();
    let backup = dir.path().join("backup");
    fs::hard_link(p.join(".enabled"), &backup).unwrap();
    store::request(&p, Request::Disable {}).unwrap();
    fs::remove_file(backup).unwrap();
    assert!(!store::enabled(&p));
}

#[test]
fn response_learning_budget_reaches_250() {
    let rows: Vec<_> = (1..=300).collect();
    let learned = project::learning_rows(&rows);
    assert_eq!((learned[64], learned.last()), (65, Some(&250)));
    assert_eq!(rows[250], 251);
}
