use super::*;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::os::unix::fs::PermissionsExt;

// Before default-on, disable removed .enabled. An existing private directory
// without a marker must stay disabled. Only initialize a newly created store.
pub(in crate::map) fn enabled(p: &Path) -> bool {
    match p.symlink_metadata() {
        Ok(m) => m.is_dir() && m.mode() & 0o077 == 0 && regular(&p.join(".enabled")),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

pub(super) fn lock(p: &Path) -> Result<File> {
    if !p.try_exists().map_err(|_| IO)? {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(p.parent().ok_or(IO)?)
            .map_err(|_| IO)?;
        // Publish the marker with its directory. A concurrent disable must
        // never be undone by a late initializer.
        let dir = tempfile::tempdir_in(p.parent().ok_or(IO)?).map_err(|_| IO)?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).map_err(|_| IO)?;
        set(dir.path(), true)?;
        match renameat_with(CWD, dir.path(), CWD, p, RenameFlags::NOREPLACE) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(_) => return Err(IO),
        }
    }
    let dir = File::options()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::DIRECTORY).bits() as i32)
        .open(p)
        .map_err(|_| IO)?;
    dir.try_lock().map_err(|_| ("unavailable", "map_busy"))?;
    if dir.metadata().map_err(|_| IO)?.mode() & 0o077 != 0 {
        return Err(IO);
    }
    Ok(dir)
}

pub(super) fn set(p: &Path, on: bool) -> Result<()> {
    let marker = p.join(".enabled");
    if on {
        File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(marker)
            .map_err(|_| IO)?;
    } else {
        // Unlink the marker even if a backup has made it multiply linked.
        // Removing the backup later must not silently turn learning back on.
        if let Err(e) = fs::remove_file(marker)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(IO);
        }
    }
    Ok(())
}
