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

fn lookup(id: &str, personal: bool, dirs: &[PathBuf]) -> Result<Launch> {
    let simple = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && s.len() <= 120
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if !simple(id) {
        return Err(BAD);
    }
    let path = dirs
        .iter()
        .map(|root| root.join(format!("{id}.desktop")))
        .find(|p| p.is_file())
        .ok_or(BAD)?;
    let entry = fs::read_to_string(&path).map_err(|_| BAD)?;
    let lines = entry
        .lines()
        .skip_while(|s| *s != "[Desktop Entry]")
        .skip(1)
        .take_while(|s| !s.starts_with('['));
    let value = |key: &str| lines.clone().find_map(|s| s.strip_prefix(key));
    if value("Type=") != Some("Application")
        || value("Terminal=") == Some("true")
        || value("Hidden=") == Some("true")
    {
        return Err(BAD);
    }
    let categories = value("Categories=")
        .ok_or(BAD)?
        .split(';')
        .collect::<Vec<_>>();
    if !categories.iter().any(|s| {
        matches!(
            *s,
            "Utility" | "Development" | "Office" | "Graphics" | "Education" | "FileManager"
        )
    }) || categories.iter().any(|s| {
        matches!(
            *s,
            "WebBrowser" | "TerminalEmulator" | "Network" | "Settings"
        )
    }) {
        return Err(BAD);
    }
    // Accept only direct file-less launches. Never evaluate desktop Exec as a shell.
    let mut exec = value("Exec=").ok_or(BAD)?.split_ascii_whitespace();
    let name = exec.next().ok_or(BAD)?;
    let name = name.strip_prefix("/usr/bin/").unwrap_or(name);
    // GIO handles argument expansion on the personal desktop. Private routing
    // requires the actual child PID and must never activate a host registration.
    if path.parent() != Some(std::path::Path::new(SYSTEM))
        || !simple(name)
        || exec.any(|s| !matches!(s, "%u" | "%U" | "%f" | "%F"))
    {
        if personal {
            crate::require_executable("/usr/bin/gio", "application_missing")?;
            return Ok(Launch::Desktop(path));
        }
        return Err(BAD);
    }
    let path = format!("/usr/bin/{name}");
    crate::require_executable(&path, "application_missing")?;
    Ok(Launch::Direct(path))
}
pub(super) fn available(personal: bool) -> Result<Vec<String>> {
    let dirs = roots(personal);
    let mut ids = std::collections::BTreeSet::new();
    for root in &dirs {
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
                && lookup(id, personal, &dirs).is_ok()
            {
                ids.insert(id.to_owned());
            }
        }
    }
    Ok(ids.into_iter().collect())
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
