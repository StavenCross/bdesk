//! Keep the personal operator panel usable if the private stream breaks.
//! A replacement connection could belong to another desktop. Never reconnect
//! or repeat input. Only opening a new viewer creates a new connection.
use super::{Any, BYTES, Duration, Request, Value, json, service};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
};

pub(super) struct Client {
    stream: Option<BufReader<UnixStream>>,
    pub image: Vec<u8>,
    pub notice: String,
}
fn connect() -> crate::Result<UnixStream> {
    let stream = service::connect(
        service::Target::Private,
        "view",
        &service::runtime()?.join(bdesk::package::endpoint("view")),
    )?;
    service::secure(&stream)?;
    // A stalled frame must not monopolize the personal Stop button.
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|_| ("unavailable", "viewer_timeout"))?;

    Ok(stream)
}
impl Client {
    pub fn open() -> Self {
        let (stream, notice) = match connect() {
            Ok(socket) => (Some(BufReader::new(socket)), String::new()),
            // The tray has no terminal. Show the failure even when both services
            // are down. The independent personal panel can come online later.
            Err(error) => (None, crate::health::message(error.1).into()),
        };
        Self {
            stream,
            image: vec![],
            notice,
        }
    }
    pub fn connected(&self) -> bool {
        self.stream.is_some()
    }
    pub fn request(&mut self, request: Request) -> Value {
        if self.connected() {
            if let Ok(status) = self.exchange(&request) {
                return status;
            }
            self.stream = None;
            self.image.clear();
            self.notice = guidance(&request, "unknown", "viewer_disconnected");
        }
        json!({"loss":"viewer_disconnected"})
    }
    fn exchange(&mut self, request: &Request) -> Any<Value> {
        let stream = self.stream.as_mut().ok_or("disconnected")?;
        writeln!(stream.get_mut(), "{}", serde_json::to_string(request)?)?;
        let mut line = String::new();
        stream
            .by_ref()
            .take(crate::workspace::view::paste::WIRE_LIMIT)
            .read_line(&mut line)?;
        let response: Value = serde_json::from_str(&line)?;
        if let Some(code) = response["code"].as_str() {
            self.notice = guidance(
                request,
                response["status"].as_str().unwrap_or("unknown"),
                code,
            )
        } else if !matches!(request, Request::Status | Request::Frame) {
            self.notice.clear()
        }
        let status = &response["data"];
        if matches!(request, Request::Frame) {
            if status["bytes"] == BYTES {
                self.image.resize(BYTES, 0);
                stream.read_exact(&mut self.image)?;
            } else {
                self.image.clear()
            }
        }
        Ok(status.clone())
    }
}

fn guidance(request: &Request, status: &str, code: &str) -> String {
    let op = match request {
        Request::Take | Request::Claim => "takeover",
        Request::Return | Request::IdleReturn | Request::Back => "handback",
        Request::Stop => "Stop",
        Request::Input(_) => "input",
        Request::PasteTarget => "paste",
        Request::Status | Request::Frame => return crate::health::message(code).into(),
    };
    if status == "unknown" {
        let check = if matches!(request, Request::Input(_) | Request::PasteTarget) {
            "Inspect first."
        } else {
            "Check control first."
        };
        format!("Private {op} uncertain. {check}")
    } else {
        format!("Private {op} · {}", crate::health::message(code))
    }
}

#[test]
fn incomplete_frame_revokes_private_channel_and_discards_pixels() {
    use std::net::Shutdown;
    let (socket, mut peer) = UnixStream::pair().unwrap();
    let mut client = Client {
        stream: Some(BufReader::new(socket)),
        image: vec![7; 32],
        notice: String::new(),
    };
    writeln!(
        peer,
        "{}",
        json!({"status":"verified","data":{"bytes":BYTES,"mine":true}})
    )
    .unwrap();
    peer.write_all(&[1, 2, 3]).unwrap();
    peer.shutdown(Shutdown::Write).unwrap();
    let reply = client.request(Request::Frame);
    assert_eq!(reply["loss"], "viewer_disconnected");
    assert!(client.image.is_empty() && !client.connected());
    assert_eq!(client.request(Request::Back)["loss"], "viewer_disconnected");
    let mut sent = String::new();
    peer.read_to_string(&mut sent).unwrap();
    assert_eq!(sent, "\"Frame\"\n");
}

#[test]
fn uncertain_takeover_names_operation_and_asks_for_inspection() {
    let (socket, mut peer) = UnixStream::pair().unwrap();
    let mut client = Client {
        stream: Some(BufReader::new(socket)),
        image: vec![],
        notice: String::new(),
    };
    writeln!(
        peer,
        "{}",
        json!({"status":"unknown","code":"viewer_timeout"})
    )
    .unwrap();
    client.request(Request::Take);
    assert_eq!(
        client.notice,
        "Private takeover uncertain. Check control first."
    );
}
