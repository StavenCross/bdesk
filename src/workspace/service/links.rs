use super::*;
use bdesk::checkout::Control;
// A desktop OpenURI event is local to the display. Never give a desktop
// app a checkout ticket or start a controller on behalf of a stale handler.
fn web(url: &str) -> bool {
    url.len() <= 65536
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        && url.split_once("://").is_some_and(|(scheme, rest)| {
            (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
                && !rest.is_empty()
                && !rest.starts_with(['/', '?', '#', '\\'])
        })
}

fn peer(stream: &UnixStream) -> Result<u32> {
    let pid = socket_peercred(stream)
        .map_err(|_| IO)?
        .pid
        .as_raw_nonzero()
        .get() as u32;
    if fs::read_link(format!("/proc/{pid}/exe")).map_err(|_| IO)?
        != env::current_exe().map_err(|_| IO)?
    {
        return Err(BAD);
    }
    Ok(pid)
}

pub(crate) fn open_web(url: &str) -> Result<()> {
    if !web(url) {
        return Err(BAD);
    }
    let arg = env::var("XDG_RUNTIME_DIR").map_err(|_| IO)?;
    let root = std::path::Path::new(&arg);
    let path = root
        .parent()
        .ok_or(IO)?
        .join(bdesk::package::PRIVATE)
        .join(endpoint("control"));
    let mut stream = UnixStream::connect(path).map_err(|_| IO)?;
    secure(&stream)?;
    peer(&stream)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .map_err(|_| IO)?;
    let request = Request {
        session: None,
        proof: String::new(),
        op: "open-web".into(),
        arg,
        body: url.into(),
    };
    serde_json::to_writer(&stream, &request).map_err(|_| IO)?;
    stream.write_all(b"\n").map_err(|_| IO)?;
    if read_line(&stream)? == b"ok\n" {
        Ok(())
    } else {
        Err(IO)
    }
}

fn operator(state: &mut super::super::seat::State) -> Result<Option<Instant>> {
    state.control.expire(Instant::now());
    if state.stopped || state.display_lost || state.flight.is_some() {
        return Err(BAD);
    }
    match &state.control {
        Control::Paused => Err(BAD),
        Control::Human => Ok(None),
        Control::Agent { expires, .. } => Ok(Some(*expires)),
    }
}

impl Server {
    pub(super) fn respond_link(&mut self, r: &Request, mut stream: UnixStream) -> Result<()> {
        if self.target != Target::Private
            || r.session.is_some()
            || !r.proof.is_empty()
            || !web(&r.body)
        {
            return Err(BAD);
        }
        let desktop = self.desktop.as_mut().ok_or(IO)?;
        if !desktop.workspace_sender(peer(&stream)?) {
            return Err(BAD);
        }
        let Backend::Private(ws) = &mut desktop.backend else {
            return Err(BAD);
        };
        if ws.dir.path() != std::path::Path::new(&r.arg) {
            return Err(BAD);
        }
        let owner = operator(&mut *self.seat.get()?)?;
        ws.open_page(
            &mut desktop.browser,
            || {
                let mut state = self.seat.get()?;
                if operator(&mut state)? != owner || !caller_present(&stream) {
                    return Err(BAD);
                }
                Ok(state)
            },
            &r.body,
        )?;
        stream.write_all(b"ok\n").map_err(|_| LOST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_web_arguments() {
        for url in [
            "https://example.invalid/a?x=%23&y=2",
            "HTTP://localhost:8080/",
        ] {
            assert!(web(url));
        }
        for url in [
            "file:///tmp/index",
            "https:///",
            "https://?a",
            "--app=https://x",
            "https://x\na",
            "javascript:alert(1)",
        ] {
            assert!(!web(url));
        }
    }
    #[test]
    fn link_needs_a_current_operator() {
        let seat = Seat::default();
        assert!(operator(&mut seat.get().unwrap()).is_err());
        seat.get().unwrap().control = Control::Human;
        assert_eq!(operator(&mut seat.get().unwrap()).unwrap(), None);
        seat.get().unwrap().stopped = true;
        assert!(operator(&mut seat.get().unwrap()).is_err());
    }
}
