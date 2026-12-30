//! Parse supported system application entries without evaluating a shell.
use super::*;
const BAD: (&str, &str) = ("refused", "unsupported_application");
const SYSTEM: &str = "/usr/share/applications";
fn roots(personal: bool) -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(SYSTEM)];
    if personal {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            roots.extend([
                home.join(".local/share/applications"),
                home.join(".local/share/flatpak/exports/share/applications"),
            ]);
        }
        roots.extend([
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
        ]);
    }
    roots
}

pub(super) enum Launch {
    Direct(String),
    Desktop(PathBuf),
}

pub(super) fn resolve(id: &str, personal: bool) -> Result<Launch> {
    lookup(id, personal, &roots(personal))
}

fn simple(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.len() <= 120
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

// Registration can exist even when this desktop cannot launch it.
struct Entry {
    name: String,
    route: &'static str,
    launch: Option<Launch>,
}

fn entry(id: &str, personal: bool, dirs: &[PathBuf]) -> Result<Entry> {
    if !simple(id) {
        return Err(BAD);
    }
    let path = dirs
        .iter()
        .map(|root| root.join(format!("{id}.desktop")))
        .find(|p| p.is_file())
        .ok_or(BAD)?;
    let contents = fs::read_to_string(&path).map_err(|_| BAD)?;
    let lines = contents
        .lines()
        .skip_while(|s| *s != "[Desktop Entry]")
        .skip(1)
        .take_while(|s| !s.starts_with('['));
    let value = |key: &str| lines.clone().find_map(|s| s.strip_prefix(key));
    if value("Type=") != Some("Application") || value("Hidden=") == Some("true") {
        return Err(BAD);
    }
    let name = value("Name=")
        .filter(|n| !n.is_empty() && n.len() <= 120 && !n.chars().any(char::is_control))
        .unwrap_or(id);
    let mut exec = value("Exec=").ok_or(BAD)?.split_ascii_whitespace();
    let command = exec.next().ok_or(BAD)?;
    let program = command.strip_prefix("/usr/bin/").unwrap_or(command);
    let binary = format!("/usr/bin/{program}");
    // Never bypass dedicated profile handling via desktop files or exported web apps.
    let browser = |s: &str| {
        matches!(
            s,
            "chrome" | "google-chrome" | "google-chrome-stable" | "com.google.Chrome"
        ) || s.starts_with("chrome-")
    };
    let (route, launch) = if browser(id)
        || std::iter::once(command)
            .chain(exec.clone())
            .any(|s| browser(s.trim_matches('"').rsplit('/').next().unwrap_or_default()))
    {
        ("browser", None)
    } else if value("Terminal=") == Some("true") {
        ("terminal_required", None)
    } else if path.parent() != Some(std::path::Path::new(SYSTEM))
        || !simple(program)
        || exec.any(|s| !matches!(s, "%u" | "%U" | "%f" | "%F"))
    {
        // Only GIO expands arguments. The private workspace needs the direct child PID.
        if crate::require_executable("/usr/bin/gio", "application_missing").is_err() {
            ("launcher_missing", None)
        } else if personal {
            ("desktop", Some(Launch::Desktop(path)))
        } else {
            ("personal_only", None)
        }
    } else if crate::require_executable(&binary, "application_missing").is_ok() {
        ("direct", Some(Launch::Direct(binary)))
    } else {
        ("application_missing", None)
    };
    Ok(Entry {
        name: name.to_owned(),
        route,
        launch,
    })
}

fn lookup(id: &str, personal: bool, dirs: &[PathBuf]) -> Result<Launch> {
    let e = entry(id, personal, dirs)?;
    e.launch.ok_or(match e.route {
        "application_missing" | "launcher_missing" => ("unavailable", "application_missing"),
        "browser" => ("refused", "use_browser"),
        "terminal_required" => ("refused", "terminal_required"),
        _ => BAD,
    })
}

fn ids(dirs: &[PathBuf]) -> Result<std::collections::BTreeSet<String>> {
    let mut ids = std::collections::BTreeSet::new();
    for root in dirs {
        let entries = match fs::read_dir(root) {
            Ok(v) => v,
            Err(_) if root != std::path::Path::new(SYSTEM) => continue,
            Err(_) => return Err(("unavailable", "application_catalog")),
        };
        for entry in entries.flatten() {
            if let Some(id) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_suffix(".desktop"))
            {
                ids.insert(id.to_owned());
            }
        }
    }
    Ok(ids)
}

pub(super) fn available(personal: bool) -> Result<Vec<String>> {
    let dirs = roots(personal);
    Ok(ids(&dirs)?
        .into_iter()
        .filter(|id| lookup(id, personal, &dirs).is_ok())
        .collect())
}

pub(super) fn search(query: &str, personal: bool) -> Result<Value> {
    matches_in(query, personal, &roots(true))
}

fn matches_in(query: &str, personal: bool, dirs: &[PathBuf]) -> Result<Value> {
    if query.trim().is_empty() || query.len() > 120 {
        return Err(("refused", "invalid_query"));
    }
    let key = query.to_lowercase();
    let mut rows = Vec::new();
    for id in ids(dirs)? {
        let Ok(e) = entry(&id, personal, dirs) else {
            continue;
        };
        if id.to_lowercase().contains(&key) || e.name.to_lowercase().contains(&key) {
            rows.push(json!({"id":id,"name":e.name,"route":e.route}));
        }
    }
    rows.sort_by_key(|row| row["id"] != query);
    let more = rows.len() > 8;
    rows.truncate(8);
    Ok(json!({"matches":rows,"more":more}))
}
#[test]
fn registered_launch_preserves_arguments_and_stays_personal() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("example.desktop");
    let dirs = [dir.path().to_path_buf()];
    fs::write(
        &entry,
        "[Desktop Entry]\nType=Application\nCategories=Utility;\nExec=example --editor %U\n",
    )
    .unwrap();
    assert!(matches!(lookup("example",true,&dirs),Ok(Launch::Desktop(path)) if path==entry));
    assert!(lookup("example", false, &dirs).is_err());
    assert!(lookup("../example", true, &dirs).is_err());
}

#[test]
fn registrations_have_separate_routes() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let dirs = [a.path().to_owned(), b.path().to_owned()];
    let add = |dir: usize, id: &str, exec: &str| {
        fs::write(
            dirs[dir].join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=Example {id}\nExec={exec}\n"),
        )
        .unwrap();
    };
    add(0, "editor", "example --edit %U\nCategories=Settings;");
    add(1, "editor", "other");
    add(0, "hidden", "example\nHidden=true");
    add(1, "hidden", "other");
    add(0, "shell", "example\nTerminal=true");
    add(0, "browser", "google-chrome-stable %U");
    add(0, "broken", "");
    assert!(lookup("editor", true, &dirs).is_ok());
    assert!(lookup("editor", false, &dirs).is_err());
    assert!(lookup("browser", true, &dirs).is_err());
    assert!(lookup("shell", true, &dirs).is_err());
    assert!(lookup("absent", true, &dirs).is_err());
    let rows = matches_in("EXAMPLE", false, &dirs).unwrap();
    assert_eq!(rows["matches"].as_array().unwrap().len(), 3);
    assert_eq!(rows["matches"][0]["route"], "browser");
    assert_eq!(rows["matches"][1]["route"], "personal_only");
    assert_eq!(rows["matches"][2]["route"], "terminal_required");
    assert_eq!(
        matches_in("absent", false, &dirs).unwrap()["matches"],
        json!([])
    );
}
