//! Guest-only portal. Stop at request boundaries without prompting a person.
use super::*;
use std::{collections::HashMap, path::Path};
use zbus::{
    message::Header,
    zvariant::{OwnedObjectPath, OwnedValue, Value as Variant},
};
type Props = HashMap<String, OwnedValue>;
const SESSION: &str = "/org/freedesktop/portal/desktop/session/lab";
fn mark(name: &str) {
    fs::write(name, []).unwrap()
}
fn exists(name: &str) -> bool {
    Path::new(name).exists()
}
fn interrupt() {
    let invoke = |op: &str| {
        let out = Command::new(support::BIN)
            .args(["personal", op])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let stopped = support::personal_stop(env::var_os("XDG_RUNTIME_DIR").unwrap());
    let handback = invoke("handback");
    if stopped["data"]["in_flight"] == "screen-check" && handback["code"] == "in_flight" {
        mark("blocked")
    }
}
pub(super) fn preflight() {
    if fs::remove_file("preflight").is_ok() {
        interrupt()
    }
}
struct Session;
#[zbus::interface(name = "org.freedesktop.portal.Session")]
impl Session {
    fn close(&self) {
        mark("closed")
    }
}
struct Request;
#[zbus::interface(name = "org.freedesktop.portal.Request")]
impl Request {
    fn close(&self) {
        mark("cancelled")
    }
}
struct Portal(Connection);
impl Portal {
    fn issue(&self, header: Header<'_>, name: &str, opts: Props) -> OwnedObjectPath {
        mark(name);
        let sender = header
            .sender()
            .unwrap()
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let token = <&str>::try_from(&opts["handle_token"]).unwrap();
        let path = OwnedObjectPath::try_from(format!(
            "/org/freedesktop/portal/desktop/request/{sender}/{token}"
        ))
        .unwrap();
        let bus = self.0.clone();
        let reply = path.clone();
        let pending = name == "start";
        let stop = exists(&format!("stop-{name}"));
        thread::spawn(move || {
            if pending {
                bus.object_server().at(reply.as_str(), Request).unwrap();
            }
            if stop {
                interrupt();
            }
            if !pending {
                let props = HashMap::from([("session_handle", Variant::from(SESSION))]);
                bus.emit_signal(
                    None::<&str>,
                    reply.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(0u32, props),
                )
                .unwrap();
            }
        });
        path
    }
}
#[zbus::interface(name = "org.freedesktop.portal.ScreenCast")]
impl Portal {
    fn create_session(&self, opts: Props, #[zbus(header)] h: Header<'_>) -> OwnedObjectPath {
        self.issue(h, "create", opts)
    }
    fn select_sources(
        &self,
        _session: OwnedObjectPath,
        opts: Props,
        #[zbus(header)] h: Header<'_>,
    ) -> OwnedObjectPath {
        self.issue(h, "select", opts)
    }
    fn start(
        &self,
        _session: OwnedObjectPath,
        _parent: String,
        opts: Props,
        #[zbus(header)] h: Header<'_>,
    ) -> OwnedObjectPath {
        self.issue(h, "start", opts)
    }
}
pub(super) fn exercise(bus: &Connection, call: impl Fn(&str) -> Value) {
    bus.object_server().at(SESSION, Session).unwrap();
    bus.object_server()
        .at("/org/freedesktop/portal/desktop", Portal(bus.clone()))
        .unwrap();
    bus.request_name("org.freedesktop.portal.Desktop").unwrap();
    for (index, stage) in ["preflight", "stop-create", "stop-select", "stop-start"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(call("checkout")["status"], "verified");
        mark(stage);
        let result = call("screen-check");
        assert!(
            exists("blocked"),
            "{stage} stop was unguarded, code {}",
            result["code"]
        );
        assert_eq!(result["code"], "stopped");
        for (i, name) in ["create", "select", "start"].into_iter().enumerate() {
            assert_eq!(exists(name), i < index, "{stage} {name}");
        }
        assert_eq!(exists("closed"), index > 0);
        assert_eq!(exists("cancelled"), index == 3);
        assert_eq!(call("handback")["status"], "verified");
        for file in [
            stage,
            "blocked",
            "closed",
            "cancelled",
            "create",
            "select",
            "start",
        ] {
            let _ = fs::remove_file(file);
        }
    }
}
