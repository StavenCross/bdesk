//! Keep app state under a private home. The bus, Xauthority and link handler
//! belong to one disposable display and must never outlive it.
use super::*;
pub(super) const UNSAFE: (&str, &str) = ("refused", "private_profile_unverified");
pub(super) fn profile(home: &Path, name: &str) -> Result<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    if !home.is_absolute() {
        return Err(UNSAFE);
    }
    let mut dir = home.to_owned();
    // Flatpak adds its app ID and Chromium adds a Unix socket name.
    // A deep home makes Electron abort on Linux's socket path limit.
    let apps = if bdesk::package::PACKAGED {
        ".bdesk-apps"
    } else {
        ".bdesk-dev-apps"
    };
    let parts: &[&str] = if name == "apps" {
        &[apps]
    } else {
        &[".local", "share", bdesk::package::PRIVATE, "profiles", name]
    };
    for &part in parts {
        dir.push(part);
        let created = match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(_) => return Err(UNSAFE),
        };
        let m = dir.symlink_metadata().map_err(|_| UNSAFE)?;
        if !m.is_dir() || m.uid() != rustix::process::getuid().as_raw() || m.mode() & 0o022 != 0 {
            return Err(UNSAFE);
        }
        if Some(&part) == parts.last() {
            if m.mode() & 0o077 != 0 {
                return Err(UNSAFE);
            }
            // A name alone never authorizes adopting an existing profile.
            let marker = dir.join(".bdesk-private");
            if created {
                fs::OpenOptions::new()
                    .mode(0o600)
                    .write(true)
                    .create_new(true)
                    .open(&marker)
                    .map_err(|_| UNSAFE)?;
            }
            if !marker.symlink_metadata().is_ok_and(|m| {
                m.is_file()
                    && m.len() == 0
                    && m.nlink() == 1
                    && m.uid() == rustix::process::getuid().as_raw()
            }) {
                return Err(UNSAFE);
            }
        }
    }
    Ok(dir)
}

impl Workspace {
    pub(super) fn app_command(&self, exe: impl AsRef<std::ffi::OsStr>) -> Result<Command> {
        let home = env::var_os("HOME").ok_or(UNSAFE)?;
        let apps = profile(Path::new(&home), "apps")?;
        let mut cmd = self.command(exe);
        let root = self.dir.path();
        // Use the same HTTP defaults for GIO in the app and in its portal.
        let paths = |key: &str, rest: &[&str]| {
            env::join_paths(
                std::iter::once(root.join(key)).chain(rest.iter().map(std::path::PathBuf::from)),
            )
            .map_err(|_| FAILED)
        };
        cmd.env("HOME", apps)
            .env("XDG_CONFIG_DIRS", paths(".config", &["/etc/xdg"])?)
            .env(
                "XDG_DATA_DIRS",
                paths(".local/share", &["/usr/local/share", "/usr/share"])?,
            );
        Ok(cmd)
    }
}

pub(super) fn install_handler(root: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::symlink;
    let apps = root.join(".local/share/applications");
    let config = root.join(".config");
    fs::create_dir_all(&apps)?;
    fs::create_dir_all(&config)?;
    // Keep application paths and Desktop Entry field codes out of Exec.
    let exe = root.join("bdesk-web");
    symlink(env::current_exe()?, &exe)?;
    let path = exe
        .to_str()
        .filter(|p| {
            p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-._".contains(&b))
        })
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    fs::write(
        apps.join("bdesk-web.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Bdesk Chrome\nNoDisplay=true\nExec={path} open-web %u\nMimeType=x-scheme-handler/http;x-scheme-handler/https;\n"
        ),
    )?;
    fs::write(
        config.join("mimeapps.list"),
        "[Default Applications]\nx-scheme-handler/http=bdesk-web.desktop;\nx-scheme-handler/https=bdesk-web.desktop;\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistent_home_is_private_and_not_the_browser_profile() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home = tempfile::tempdir().unwrap();
        let dir = profile(home.path(), "apps").unwrap();
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        let setting = dir.join("fixture");
        fs::write(&setting, b"saved").unwrap();
        assert_eq!(
            fs::read(profile(home.path(), "apps").unwrap().join("fixture")).unwrap(),
            b"saved"
        );
        assert_ne!(dir, profile(home.path(), "native-chrome").unwrap());
        let other = tempfile::tempdir().unwrap();
        symlink(&dir, other.path().join(dir.file_name().unwrap())).unwrap();
        assert!(profile(other.path(), "apps").is_err());
    }

    #[test]
    fn handler_is_scoped_to_web_links_and_the_disposable_workspace() {
        let dir = tempfile::tempdir().unwrap();
        install_handler(dir.path()).unwrap();
        let body = fs::read_to_string(dir.path().join(".config/mimeapps.list")).unwrap();
        assert!(body.contains("x-scheme-handler/https=bdesk-web.desktop"));
        assert!(body.contains("x-scheme-handler/http=bdesk-web.desktop"));
        assert!(!body.contains("file"));
        let desktop = fs::read_to_string(
            dir.path()
                .join(".local/share/applications/bdesk-web.desktop"),
        )
        .unwrap();
        assert!(desktop.contains(" %u"));
    }
}
