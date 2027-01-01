//! One nonblocking directory lock covers every writer and rotation.
use rustix::fs::{self, Mode, OFlags};
use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};
const ACTIVE: &str = "bdesk.jsonl";
const OLD: &str = "bdesk.jsonl.1";
const LIMIT: u64 = 50 * 1024 * 1024;
const WEEK: Duration = Duration::from_secs(7 * 86400);
fn require(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}
fn local(dir: &File) -> io::Result<()> {
    // ext, XFS, btrfs and tmpfs. Unknown filesystems cannot opt in implicitly.
    require(matches!(
        fs::fstatfs(dir)?.f_type as u64,
        0xef53 | 0x58465342 | 0x9123683e | 0x01021994
    ))
}
fn directory(home: &Path) -> io::Result<File> {
    let mut dir = File::open(home)?;
    let uid = rustix::process::getuid().as_raw();
    for name in [".local", "state", "bdesk", "diagnostics"] {
        local(&dir)?;
        let meta = dir.metadata()?;
        require(meta.uid() == uid && meta.mode() & 0o022 == 0)?;
        let open = || {
            fs::openat(
                &dir,
                name,
                OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
        };
        let fd = match open() {
            Err(rustix::io::Errno::NOENT) => {
                match fs::mkdirat(&dir, name, Mode::RWXU) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => (),
                    Err(e) => return Err(e.into()),
                }
                open()?
            }
            result => result?,
        };
        dir = File::from(fd);
    }
    local(&dir)?;
    let meta = dir.metadata()?;
    require(meta.uid() == uid && meta.mode() & 0o077 == 0)?;
    dir.try_lock()?;
    Ok(dir)
}
fn existing(dir: &File, name: &str) -> io::Result<Option<File>> {
    match fs::openat(
        dir,
        name,
        OFlags::RDWR | OFlags::APPEND | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
        Ok(fd) => {
            let f = File::from(fd);
            let m = f.metadata()?;
            require(
                m.is_file()
                    && m.nlink() == 1
                    && m.mode() & 0o077 == 0
                    && m.uid() == rustix::process::getuid().as_raw(),
            )?;
            // Use creation time so a busy writer cannot retain early records forever.
            if m.created()?.elapsed().unwrap_or_default() >= WEEK || m.len() > LIMIT {
                fs::unlinkat(dir, name, fs::AtFlags::empty())?;
                Ok(None)
            } else {
                Ok(Some(f))
            }
        }
    }
}
// The directory is locked. Keep completed lines if a writer exited mid-record.
fn discard_partial_tail(file: &File) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let len = file.metadata()?.len();
    let mut end = len;
    let mut chunk = [0; 1024];
    while end > 0 {
        let start = end.saturating_sub(chunk.len() as u64);
        let bytes = &mut chunk[..(end - start) as usize];
        file.read_exact_at(bytes, start)?;
        if let Some(pos) = bytes.iter().rposition(|&b| b == b'\n') {
            let complete = start + pos as u64 + 1;
            if complete < len {
                file.set_len(complete)?;
            }
            return Ok(());
        }
        end = start;
    }
    file.set_len(0)
}

fn append(dir: &File, line: &[u8], limit: u64) -> io::Result<()> {
    require(line.len() as u64 <= limit)?;
    existing(dir, OLD)?;
    let mut file = existing(dir, ACTIVE)?;
    if let Some(f) = &file {
        discard_partial_tail(f)?;
    }
    if let Some(f) = &file
        && f.metadata()?.len() + line.len() as u64 > limit
    {
        fs::renameat(dir, ACTIVE, dir, OLD)?;
        file = None;
    }
    let mut file = match file {
        Some(f) => f,
        None => File::from(fs::openat(
            dir,
            ACTIVE,
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?),
    };
    file.write_all(line)
}
pub fn selected() -> bool {
    let Some(home) = std::env::home_dir() else {
        return false;
    };
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    bdesk::package::PACKAGED
        && home
            .join(".local/share/bdesk/current/bin/bdesk")
            .canonicalize()
            .is_ok_and(|p| p == exe)
}
pub fn write(line: &[u8]) -> io::Result<()> {
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    // The installer holds this same directory exclusively while switching.
    let selector = File::open(home.join(".local/share/bdesk"))?;
    selector.try_lock_shared()?;
    require(selected())?;
    let dir = directory(&home)?;
    append(&dir, line, LIMIT)
}
#[test]
#[ignore = "file-backed local test only"]
fn bounded_rotation_refuses_links_and_contention() {
    let home = tempfile::tempdir().unwrap();
    let dir = directory(home.path()).unwrap();
    assert!(directory(home.path()).is_err());
    append(&dir, b"abc\n", 4).unwrap();
    append(&dir, b"def\n", 4).unwrap();
    let root = home.path().join(".local/state/bdesk/diagnostics");
    assert_eq!(std::fs::read(root.join(OLD)).unwrap(), b"abc\n");
    std::fs::remove_file(root.join(ACTIVE)).unwrap();
    std::os::unix::fs::symlink(root.join(OLD), root.join(ACTIVE)).unwrap();
    assert!(append(&dir, b"x", 4).is_err());
}

#[test]
#[ignore = "file-backed local test only"]
fn interrupted_write_preserves_complete_records() {
    let home = tempfile::tempdir().unwrap();
    let dir = directory(home.path()).unwrap();
    append(&dir, b"{}\n{", 4096).unwrap();
    let root = home.path().join(".local/state/bdesk/diagnostics");
    File::options()
        .append(true)
        .open(root.join(ACTIVE))
        .unwrap()
        .write_all(&[b'x'; 2048])
        .unwrap();
    append(&dir, b"[]\n", 128).unwrap();
    let data = std::fs::read(
        home.path()
            .join(".local/state/bdesk/diagnostics/bdesk.jsonl"),
    )
    .unwrap();
    assert_eq!(data, b"{}\n[]\n");
}
