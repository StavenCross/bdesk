//! Packaged binaries resolve their own immutable directory, even via a symlink.
use std::path::PathBuf;
#[cfg(feature = "diagnostics")]
pub const EDITION: &str = "diagnostics";
#[cfg(not(feature = "diagnostics"))]
pub const EDITION: &str = "production";
#[cfg(feature = "diagnostics")]
pub const LABEL: &str = "Bdesk DEVELOPMENT ONLY — LOGGING AND LOCAL TELEMETRY ENABLED";
#[cfg(not(feature = "diagnostics"))]
pub const LABEL: &str = "Bdesk";
pub const PACKAGED: bool = cfg!(feature = "packaged");
pub const PRIVATE: &str = if PACKAGED {
    "bdesk-release"
} else {
    "bdesk-dev"
};
pub const PERSONAL: &str = if PACKAGED {
    "bdesk-release-personal"
} else {
    "bdesk-dev-personal"
};

#[cfg(feature = "packaged")]
fn root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if dir.file_name()? != "bin" {
        return None;
    }
    Some(dir.parent()?.to_owned())
}
// Only a development binary uses the system tools. A missing bundled
// runtime should remain visible instead of changing versions silently.
pub fn node() -> PathBuf {
    #[cfg(feature = "packaged")]
    if let Some(dir) = root() {
        return dir.join("bin/node");
    }
    PathBuf::from("/usr/bin/node")
}

pub fn xvfb(prefix: &std::path::Path) -> PathBuf {
    if PACKAGED {
        prefix.join("usr/bin/Xvfb")
    } else {
        PathBuf::from("/usr/bin/Xvfb")
    }
}

pub fn native() -> Option<PathBuf> {
    #[cfg(feature = "packaged")]
    return Some(root()?.join("native"));
    #[cfg(not(feature = "packaged"))]
    std::env::var_os("BDESK_TEST_PREFIX").map(PathBuf::from)
}
pub fn provider() -> Result<PathBuf, &'static str> {
    #[cfg(feature = "packaged")]
    let base = root().ok_or("provider_unavailable")?;
    #[cfg(not(feature = "packaged"))]
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cli = base.join("provider/node_modules/@playwright/mcp/cli.js");
    if !cli.is_file() {
        return Err("provider_unavailable");
    }
    if PACKAGED {
        verify_tree(&base, "provider/", PROVIDER).map_err(|_| "provider_integrity")?;
    } else {
        use sha2::{Digest, Sha256};
        let bundle =
            std::fs::read(base.join("provider/node_modules/playwright-core/lib/coreBundle.js"))
                .map_err(|_| "provider_unavailable")?;
        if format!("{:x}", Sha256::digest(bundle))
            != include_str!("../extension/patched.sha256").trim()
        {
            return Err("provider_integrity");
        }
    }
    Ok(cli)
}

pub const NATIVE: &[&str] = &[
    "native/usr/bin/openbox",
    "native/usr/bin/Xvfb",
    "native/usr/lib64/libobrender.so.32",
    "native/usr/lib64/libobt.so.2",
    "native/usr/lib64/libImlib2.so.1",
    "native/etc/xdg/openbox/rc.xml",
    "native/usr/share/themes/Clearlooks/openbox-3/themerc",
];
const PROVIDER: &[&str] = &[
    "provider/package-lock.json",
    "provider/extension/manifest.json",
    "provider/extension/lib/background.mjs",
    "provider/extension/lib/connect.js",
    "provider/node_modules/playwright-core/lib/coreBundle.js",
    "provider/node_modules/@playwright/mcp/cli.js",
    "provider/node_modules/playwright/package.json",
    "provider/node_modules/playwright-core/package.json",
];
fn verify_tree(
    root: &std::path::Path,
    prefix: &str,
    required: &[&str],
) -> Result<(), &'static str> {
    use sha2::{Digest, Sha256};
    use std::fs;
    let index = fs::read_to_string(root.join("SHA256SUMS")).map_err(|_| "missing_manifest")?;
    let mut seen = std::collections::HashSet::new();
    for line in index.lines() {
        let (hash, path) = line.split_once("  ").ok_or("invalid_manifest")?;
        if !path.starts_with(prefix) {
            continue;
        }
        if !std::path::Path::new(path)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
            || !seen.insert(path)
        {
            return Err("invalid_manifest");
        }
        let file = root.join(path);
        if !file.symlink_metadata().is_ok_and(|v| v.is_file()) {
            return Err("missing_component");
        }
        let bytes = fs::read(file).map_err(|_| "missing_component")?;
        if format!("{:x}", Sha256::digest(bytes)) != hash {
            return Err("component_changed");
        }
    }
    if required.iter().any(|name| !seen.contains(name)) {
        return Err("incomplete_manifest");
    }
    Ok(())
}

pub fn verify_native(prefix: &std::path::Path) -> Result<(), &'static str> {
    if PACKAGED {
        verify_tree(
            prefix.parent().ok_or("missing_manifest")?,
            "native/",
            NATIVE,
        )?;
    }
    Ok(())
}
#[test]
fn changed_runtime_only_blocks_its_own_component() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    for (name, required) in [("native/", NATIVE), ("provider/", PROVIDER)] {
        assert!(verify_tree(root, name, required).is_err());
    }
    let mut lines = String::new();
    for name in NATIVE.iter().chain(PROVIDER) {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"abc").unwrap();
        lines.push_str(&format!(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  {name}\n"
        ));
    }
    std::fs::write(root.join("SHA256SUMS"), &lines).unwrap();
    assert!(verify_tree(root, "native/", NATIVE).is_ok());
    std::fs::write(root.join(NATIVE[0]), b"changed").unwrap();
    assert!(verify_tree(root, "native/", NATIVE).is_err());
    assert!(verify_tree(root, "provider/", PROVIDER).is_ok());
    std::fs::remove_file(root.join(PROVIDER[0])).unwrap();
    assert!(verify_tree(root, "provider/", PROVIDER).is_err());
}

#[test]
fn mutating_endpoints_are_specific_to_the_staged_build() {
    for name in ["view", "control", "handback", "chrome-session"] {
        let a = tag(name, Some("0123456789abcdef"));
        let b = tag(name, Some("1111111111111111"));
        assert_ne!(a, b);
        assert_ne!(a, name);
        assert_eq!(tag(name, None), name);
        assert_eq!(
            std::path::Path::new(&a).with_extension("lock"),
            std::path::Path::new(&b).with_extension("lock")
        );
    }
}

// Runtime directories, checkout state and locks survive manual selection.
// Only commands from the same staged revision can drive the old process.
pub const REVISION: Option<&str> = if PACKAGED {
    option_env!("BDESK_REVISION")
} else {
    None
};
// An old process can outlive an idle installer switch. Only installed packages
// follow the selector. Standalone staged verification has no selector.
pub fn superseded() -> bool {
    if !PACKAGED {
        return false;
    }
    let (Some(home), Ok(exe)) = (std::env::home_dir(), std::env::current_exe()) else {
        return false;
    };
    let Ok(root) = home.join(".local/share/bdesk").canonicalize() else {
        return false;
    };
    exe.starts_with(root.join("packages"))
        && root.join("current/bin/bdesk").canonicalize().as_ref().ok() != Some(&exe)
}
pub fn endpoint(name: &str) -> String {
    let path = tag(name, REVISION);
    #[cfg(feature = "diagnostics")]
    return format!(
        "{name}.d-{}",
        path.strip_prefix(name).unwrap().trim_start_matches('.')
    );
    #[cfg(not(feature = "diagnostics"))]
    path
}
// An operator can still stop a different edition over the shared status socket.
pub fn service_revision() -> Option<&'static str> {
    #[cfg(feature = "diagnostics")]
    if let Some(rev) = REVISION {
        static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        return Some(ID.get_or_init(|| format!("d-{rev}")));
    }
    REVISION
}
fn tag(name: &str, revision: Option<&str>) -> String {
    match revision {
        Some(id) => format!("{name}.{:.12}", id),
        None => name.to_owned(),
    }
}

#[test]
fn package_requires_both_halves_of_window_selection() {
    for file in [
        "provider/extension/manifest.json",
        "provider/extension/lib/connect.js",
        "provider/node_modules/playwright-core/lib/coreBundle.js",
    ] {
        assert!(PROVIDER.contains(&file));
    }
}
