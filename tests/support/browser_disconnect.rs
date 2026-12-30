//! Use the disposable fixture session only. Losing queued callers
//! must leave its next CLI observation attached to the same worker and tab.
use bdesk::{
    checkout::Session,
    package::{PRIVATE, endpoint},
};
use std::{io::Write, os::unix::net::UnixStream, path::PathBuf};

pub fn drop_readers(id: &str, reference: &str) {
    let session = Session::new("hermes", "fixture", id).unwrap();
    let socket = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap())
        .join(PRIVATE)
        .join(endpoint(&format!("chrome-{}", &session.binding[..32])));
    // Keep the single worker busy on a partial line until both complete
    // requests behind it have lost their callers.
    let mut first = UnixStream::connect(&socket).unwrap();
    first.write_all(b"[").unwrap();
    let mut second = UnixStream::connect(&socket).unwrap();
    writeln!(second, "{}", serde_json::json!(["observe", [reference]])).unwrap();
    drop(second);
    let mut third = UnixStream::connect(&socket).unwrap();
    writeln!(third, "{}", serde_json::json!(["close", [reference]])).unwrap();
    drop(third);
    drop(first);
}
