//! Only integration tests can substitute the exact externally staged executable.
pub const BIN: &str = match option_env!("BDESK_TEST_BIN") {
    Some(path) => {
        assert!(cfg!(feature = "packaged") && path.as_bytes()[0] == b'/');
        path
    }
    None => env!("CARGO_BIN_EXE_bdesk"),
};

// Exercise the viewer's operator endpoint without installing a test-only CLI command.
#[allow(dead_code)]
pub fn personal_stop(runtime: impl AsRef<std::path::Path>) -> serde_json::Value {
    use std::io::{BufRead, BufReader, Write};
    let path = runtime
        .as_ref()
        .join(bdesk::package::PERSONAL)
        .join("operator");
    let mut socket = std::os::unix::net::UnixStream::connect(path).unwrap();
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    socket
        .write_all(b"{\"op\":\"stop\",\"proof\":\"\",\"arg\":\"\",\"body\":\"\"}\n")
        .unwrap();
    let line = BufReader::new(socket).lines().next().unwrap().unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["data"]["control"]["owner"], "stopped");
    reply
}
