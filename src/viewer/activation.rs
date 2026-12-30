//! Forward explicit launches to the visible viewer without competing for input.
use super::*;
use std::os::unix::net::UnixDatagram;

pub(super) struct Activation {
    socket: UnixDatagram,
    _lock: std::fs::File,
}
impl Activation {
    pub(super) fn open(request: Option<&str>) -> Any<Option<Self>> {
        // Use a filesystem socket under the existing owner-only runtime directory.
        // Serialize replacement of a stale socket with the viewer lifetime lock.
        let root = service::runtime().map_err(|_| "runtime")?;
        let path = root.join("viewer-action");
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("viewer-expanded"))?;
        match lock.try_lock() {
            Ok(()) => {
                if path.exists() {
                    std::fs::remove_file(&path)?;
                }
                let socket = UnixDatagram::bind(path)?;
                socket.set_nonblocking(true)?;
                Ok(Some(Self {
                    socket,
                    _lock: lock,
                }))
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                if let Some(command) = request {
                    let sender = UnixDatagram::unbound()?;
                    sender.set_write_timeout(Some(Duration::from_millis(250)))?;
                    for _ in 0..20 {
                        if sender.send_to(command.as_bytes(), &path).is_ok() {
                            return Ok(None);
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    return Err("viewer unavailable".into());
                }
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn next(&self) -> Option<&'static str> {
        let mut bytes = [0; 16];
        let n = self.socket.recv(&mut bytes).ok()?;
        match &bytes[..n] {
            b"full" => Some("full"),
            b"preview" => Some("preview"),
            b"toggle" => Some("toggle"),
            _ => None,
        }
    }
}

impl Window {
    pub(super) fn restore(&self) -> Any<()> {
        let atom = self
            .x
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        self.x.map_window(self.id)?;
        self.x.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ClientMessageEvent::new(32, self.id, atom, [2, 0, 0, 0, 0]),
        )?;
        self.x.flush()?;
        Ok(())
    }
}

pub(super) fn change(
    action: &str,
    win: &Window,
    src: &Client,
    status: &Value,
    manual: bool,
) -> Any<Option<(bool, bool)>> {
    match (action, win.mini) {
        ("toggle", true) if manual => return Ok(Some((true, false))),
        ("full", true) => return Ok(Some((false, false))),
        ("preview", false) if src.connected() && status["mine"] != true => {
            return Ok(Some((true, true)));
        }
        (_, false) => win.restore()?,
        _ => {}
    }
    Ok(None)
}
