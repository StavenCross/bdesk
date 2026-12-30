//! Consume a complete viewer response without storing pixels.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;

pub fn send(viewer: &mut BufReader<UnixStream>, message: Value) -> Value {
    writeln!(viewer.get_mut(), "{message}").unwrap();
    let mut line = String::new();
    viewer.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    if let Some(bytes) = reply["data"]["bytes"].as_u64() {
        assert_eq!(bytes, 1920 * 1080 * 4);
        assert_eq!(
            std::io::copy(&mut viewer.take(bytes), &mut std::io::sink()).unwrap(),
            bytes
        );
    }
    reply
}

pub fn receive(viewer: &mut BufReader<UnixStream>) -> Value {
    let reply = send(viewer, json!("Frame"));
    assert_eq!(reply["data"]["bytes"], 1920 * 1080 * 4, "{reply}");
    reply
}
