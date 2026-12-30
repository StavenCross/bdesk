//! A short-lived CLI can lose its entire process group on exit. In an installed
//! login, let the user manager own the existing idle-bounded personal worker.
use super::*;

pub(super) fn socket(binding: &str) -> Result<PathBuf> {
    if binding.len() != 32 || !binding.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    Ok(runtime()?.join(bdesk::package::endpoint(&format!("chrome-{binding}"))))
}

pub(super) fn launch(path: &std::path::Path) -> Result<Command> {
    let exe = env::current_exe().map_err(|_| OFF)?;
    let login = PathBuf::from(format!("/run/user/{}", rustix::process::getuid().as_raw()));
    if bdesk::package::REVISION.is_some()
        && bdesk::package::PACKAGED
        && path.parent().and_then(std::path::Path::parent) == Some(&login)
        && exe.parent().and_then(std::path::Path::file_name) == Some(std::ffi::OsStr::new("bin"))
    {
        let who = Session::current().map_err(|code| ("refused", code))?;
        let mut cmd = Command::new("/usr/bin/systemd-run");
        cmd.args([
            "--user",
            "--quiet",
            "--collect",
            "--wait",
            "--service-type=exec",
            "--property=PartOf=graphical-session.target",
            "--property=LimitCORE=0",
            "--property=StandardOutput=null",
            "--property=StandardError=null",
            "--",
        ])
        .arg(exe)
        .args(["browser", "serve", &who.binding[..32]]);
        Ok(cmd)
    } else {
        let mut cmd = Command::new(exe);
        cmd.args(["browser", "serve"]);
        Ok(cmd)
    }
}

#[test]
fn worker_endpoint_cannot_be_an_arbitrary_path() {
    for bad in ["", "../task", &"/".repeat(32)] {
        assert_eq!(socket(bad), Err(BAD));
    }
}

pub fn serve(binding: Option<&str>) -> Result<Value> {
    let path = match binding {
        Some(b) => socket(b)?,
        None => path()?,
    };
    let lock = fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|_| OFF)?;
    lock.try_lock().map_err(|_| OFF)?;
    if path.exists() {
        fs::remove_file(&path).map_err(|_| OFF)?
    }
    let listener = UnixListener::bind(&path).map_err(|_| OFF)?;
    listener.set_nonblocking(true).map_err(|_| OFF)?;
    let mut task = None;
    let mut deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut socket, _)) => {
                match handle(&mut socket, &mut task) {
                    Ok(true) => break,
                    Ok(false) if task.is_some() => {
                        deadline = Instant::now() + Duration::from_secs(300)
                    }
                    // A malformed or incomplete request never reached dispatch.
                    _ => continue,
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(15))
            }
            Err(_) => return Err(OFF),
        }
    }
    let _ = fs::remove_file(&path);
    Ok(json!({"disconnected":true}))
}
