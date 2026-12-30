//! Verify regular Chrome in the private display without reading browser data.
mod browser;
use super::*;
// Chrome may leave a lock behind after losing its display. Only Chrome
// can resolve it. Never unlink it or adopt a previous process.
fn available(lock: &Path) -> bool {
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    let target = match fs::read_link(lock) {
        Ok(target) => target,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    let Some((host, suffix)) = target.to_str().and_then(|v| v.rsplit_once('-')) else {
        return false;
    };
    let Some(pid) = suffix
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == suffix)
        .and_then(Pid::from_raw)
    else {
        return false;
    };
    !host.is_empty()
        && fs::read_to_string("/proc/sys/kernel/hostname")
            .is_ok_and(|name| name.strip_suffix('\n') == Some(host))
        && matches!(
            pidfd_open(pid, PidfdFlags::empty()),
            Err(rustix::io::Errno::SRCH)
        )
}
#[test]
fn private_chrome_rejects_adoption_and_redirection() {
    use std::os::unix::fs::symlink;
    let home = tempfile::tempdir().unwrap();
    let root = private_root(home.path()).unwrap();
    assert_eq!(private_root(home.path()).unwrap(), root);
    let other = tempfile::tempdir().unwrap();
    symlink(other.path(), root.join("Default")).unwrap();
    assert!(private_root(home.path()).is_err());
    let second = tempfile::tempdir().unwrap();
    symlink(other.path(), second.path().join(".local")).unwrap();
    assert!(private_root(second.path()).is_err());
    let third = tempfile::tempdir().unwrap();
    let foreign = third.path().join(root.strip_prefix(home.path()).unwrap());
    fs::create_dir_all(&foreign).unwrap();
    assert!(private_root(third.path()).is_err());
}

const UNSAFE: (&str, &str) = ("refused", "private_profile_unverified");
fn private_root(home: &Path) -> Result<std::path::PathBuf> {
    let name = "native-chrome";
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    if !home.is_absolute() {
        return Err(UNSAFE);
    }
    let mut dir = home.to_owned();
    for part in [".local", "share", bdesk::package::PRIVATE, "profiles", name] {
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
        if part == name {
            if m.mode() & 0o077 != 0 {
                return Err(UNSAFE);
            }
            // A name alone never authorizes adopting an existing Chrome tree.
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
    match dir.join("Default").symlink_metadata() {
        Ok(m) if m.is_dir() && m.uid() == rustix::process::getuid().as_raw() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(UNSAFE),
    }
    Ok(dir)
}
impl Workspace {
    fn chrome_process(profile: &Path, pid: u32) -> bool {
        let Ok(lock) = fs::read_link(profile.join("SingletonLock")) else {
            return false;
        };
        let owner = lock
            .to_str()
            .and_then(|s| s.rsplit_once('-'))
            .and_then(|(_, value)| value.parse::<u32>().ok());
        let Ok(expected) = Path::new("/opt/google/chrome/chrome").canonicalize() else {
            return false;
        };
        owner == Some(pid) && fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|v| v == expected)
    }

    // A cached PID may only be retired after reaping our own child.
    fn retired(&mut self, pid: u32) -> Option<bool> {
        let i = self.children.0.iter().position(|c| c.id() == pid)?;
        if self.children.0[i].try_wait().ok()?.is_none() {
            return Some(false);
        }
        drop(self.children.0.remove(i));
        Some(true)
    }

    // Forward only Secret Service to Chrome. Other private apps keep the workspace bus.
    fn secret_bus(&mut self) -> Result<String> {
        const BLOCK: (&str, &str) = ("unavailable", "login_secret_service_required");
        let path = self.dir.path().join("chrome-bus");
        let address = format!("unix:path={}", path.display());
        if let Some(pid) = self.secret_proxy
            && self.retired(pid).ok_or(BLOCK)?
        {
            self.secret_proxy = None;
            // An abrupt exit can leave a socket behind in this workspace.
            use std::os::unix::fs::FileTypeExt;
            if path
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_socket())
            {
                fs::remove_file(&path).map_err(|_| BLOCK)?;
            }
        }
        if self.secret_proxy.is_none() {
            let mut proxy = self.command("/usr/bin/xdg-dbus-proxy");
            let uid = rustix::process::getuid().as_raw();
            proxy
                .arg(format!("unix:path=/run/user/{uid}/bus"))
                .arg(&path)
                .args(["--filter", "--talk=org.freedesktop.secrets"]);
            self.secret_proxy = Some(self.spawn(proxy).map_err(|_| BLOCK)?);
        }
        wait(|| path.exists().then_some(()), BLOCK.1)?;
        let state = self
            .command("/usr/bin/timeout")
            .args(["3", "/usr/bin/busctl", "--auto-start=no"])
            .arg(format!("--address={address}"))
            .args([
                "get-property",
                "org.freedesktop.secrets",
                "/org/freedesktop/secrets/aliases/default",
                "org.freedesktop.Secret.Collection",
                "Locked",
            ])
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| BLOCK)?;
        if !state.status.success() || state.stdout != b"b false\n" {
            return Err(BLOCK);
        }
        Ok(address)
    }

    pub(super) fn private_chrome<T>(
        &mut self,
        task: &mut crate::browser::task::Private,
        before: impl Fn() -> Result<T>,
    ) -> Result<serde_json::Value> {
        let home = env::var_os("HOME").ok_or(UNSAFE)?;
        let profile = private_root(Path::new(&home))?;
        let old = self.chrome;
        let launched = self.launch_chrome(&profile, before, "about:blank");
        if self.chrome != old {
            *task = Default::default();
        }
        launched?;
        Ok(serde_json::json!({"private_window":true,"sign_in":"unchecked"}))
    }

    pub(super) fn launch_chrome<T>(
        &mut self,
        profile: &Path,
        before: impl Fn() -> Result<T>,
        page: &str,
    ) -> Result<u32> {
        let busy = ("refused", "private_chrome_in_use");
        let focused = |ws: &Self, pid| {
            Self::chrome_process(profile, pid)
                && bdesk::directed::Window::focused(&ws.x, pid).is_ok()
        };
        if let Some(pid) = self.chrome {
            if !self.retired(pid).ok_or(busy)? {
                let _flight = before()?;
                return focused(self, pid).then_some(pid).ok_or(busy);
            }
            self.chrome = None;
        }
        let lock = profile.join("SingletonLock");
        if !available(&lock) {
            return Err(busy);
        }
        let bus = self.secret_bus()?;
        let mut chrome = self.command("/usr/bin/google-chrome-stable");
        let mut dir = std::ffi::OsString::from("--user-data-dir=");
        dir.push(profile);
        chrome.env("DBUS_SESSION_BUS_ADDRESS", bus).arg(dir).args([
            "--password-store=gnome-libsecret",
            "--ozone-platform=x11",
            "--profile-directory=Default",
            "--no-first-run",
            "--no-default-browser-check",
            page,
        ]);
        let _flight = before()?;
        if !available(&lock) {
            return Err(busy);
        }
        let pid = self.spawn(chrome)?;
        self.chrome = Some(pid);
        wait(
            || focused(self, pid).then_some(pid),
            "private_chrome_window",
        )
        .map_err(|_| ("unknown", "private_chrome_window"))
    }
}
#[cfg(test)]
mod test;
