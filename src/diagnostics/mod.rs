//! Fixed categories only. Never serialize a request, response, argument or error.
mod store;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};
thread_local! {static TRACE: Cell<u64> = const {Cell::new(0)};}
static LOST: AtomicUsize = AtomicUsize::new(0);
static PENDING: AtomicUsize = AtomicUsize::new(0);
pub fn trace() -> u64 {
    TRACE.get()
}
pub fn begin(id: Option<u64>) -> Instant {
    TRACE.set(id.unwrap_or_else(|| getrandom::u64().unwrap_or_default()));
    Instant::now()
}
pub fn state() -> &'static str {
    if !store::selected() {
        "inactive"
    } else if LOST.load(Ordering::Relaxed) > 0 {
        "degraded"
    } else {
        "selected"
    }
}
fn write(line: Vec<u8>) {
    if store::write(&line).is_err() {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}
fn emit(mut event: Value, background: bool) {
    if !store::selected() {
        return;
    }
    event["time_ms"] = json!(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    event["trace"] = json!(trace());
    let mut line = event.to_string().into_bytes();
    line.push(b'\n');
    // Short-lived clients finish their own record. Services must never wait on disk.
    if !background {
        return write(line);
    }
    static SENDER: OnceLock<SyncSender<Vec<u8>>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(128);
        let _ = std::thread::Builder::new().spawn(move || {
            for line in rx {
                PENDING.fetch_sub(1, Ordering::Relaxed);
                write(line);
            }
        });
        tx
    });
    PENDING.fetch_add(1, Ordering::Relaxed);
    if sender.try_send(line).is_err() {
        PENDING.fetch_sub(1, Ordering::Relaxed);
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}
fn category(name: &str) -> &'static str {
    let name = name
        .strip_prefix("private_")
        .or_else(|| name.strip_prefix("personal_"))
        .unwrap_or(name);
    match name {
        "checkout" => "checkout",
        "release" => "release",
        "status" => "status",
        "health" => "health",
        "handback" => "handback",
        "play" => "play",
        "stop" => "stop",
        "plan" | "app_plan" => "plan",
        "inspect" | "app_inspect" => "inspect",
        "wait" | "app_wait" => "wait",
        "controls" | "app_controls" | "tree" | "web-tree" | "web" => "query",
        "press" | "invoke" | "click" | "type" | "paste" | "keys" => "input",
        "browser" => "browser",
        s if s.starts_with("browser_") => "browser",
        "screenshot" | "crop" => "capture",
        "app" => "app",
        "initialize" => "initialize",
        "tools/list" => "catalog",
        "map" => "map",
        "guide" => "guide",
        "plugin" => "plugin",
        "recipe" => "recipe",
        _ => "other",
    }
}
pub fn record(
    source: &'static str,
    desktop: &'static str,
    op: &str,
    start: Instant,
    reply: &Value,
) {
    let failed = reply["isError"] == true
        || reply.get("error").is_some()
        || reply["status"].as_str().is_some_and(|s| s != "verified");
    let reason = match reply["code"].as_str() {
        Some("stale_reference" | "stale_control" | "stale_checkout") => "stale",
        Some("busy" | "in_flight" | "checkout_busy") => "busy",
        Some("stopped" | "handback" | "human_takeover" | "human_control") => "interrupted",
        Some("connection_lost" | "browser_unavailable") => "connection",
        _ if failed => "other",
        _ => "ok",
    };
    let count = ["controls", "items", "windows", "tabs"]
        .iter()
        .find_map(|k| reply["data"][*k].as_array().map(Vec::len));
    emit(
        json!({"kind":if failed{"error"}else{"operation"},"source":source,"desktop":desktop,
        "operation":category(op),"outcome":reason,"duration_us":start.elapsed().as_micros(),
        "bytes":if category(op)=="capture" || reply["content"][1]["type"]=="image" || reply["content"][0]["type"]=="image"{None}else{Some(reply.to_string().len())},"count":count}),
        matches!(source, "controller" | "viewer"),
    );
}
pub fn desktop(name: &str) -> &'static str {
    match name {
        "private" => "private",
        "personal" => "personal",
        _ => "none",
    }
}
pub fn sample(source: &'static str, frame: Option<(Instant, u64)>) {
    thread_local! {static STATS: Cell<(Instant,u64,u64,u64)>=Cell::new((Instant::now(),0,0,0));}
    let (last, mut frames, mut slow, mut total) = STATS.get();
    if let Some((start, budget)) = frame {
        frames += 1;
        total += start.elapsed().as_micros() as u64;
        slow += u64::from(start.elapsed().as_millis() > budget as u128);
    }
    if last.elapsed().as_secs() < 1 {
        STATS.set((last, frames, slow, total));
        return;
    }
    STATS.set((Instant::now(), 0, 0, 0));
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let mut fields = stat
        .rsplit_once(')')
        .map(|p| p.1)
        .unwrap_or_default()
        .split_whitespace();
    let user = fields.nth(11).and_then(|s| s.parse::<u64>().ok());
    let kernel = fields.next().and_then(|s| s.parse::<u64>().ok());
    let rss = fields.nth(8).and_then(|s| s.parse::<i64>().ok());
    emit(
        json!({"kind":"sample","source":source,"interval_ms":last.elapsed().as_millis(),
        "frames":frames,"over_budget":slow,"render_us":total,"user_ticks":user,"system_ticks":kernel,
        "rss_pages":rss,"pending":PENDING.load(Ordering::Relaxed),"lost":LOST.load(Ordering::Relaxed)}),
        true,
    );
}
#[test]
fn unrecognized_content_is_never_returned() {
    assert_eq!(category("web-tree"), "query");
    assert_eq!(category("private_secret_marker"), "other");
    assert_eq!(category("browser_secret_marker"), "browser");
}
pub fn browser(name: &str, start: Instant, result: &crate::Result<Value>) {
    record(
        "browser",
        "none",
        name,
        start,
        result
            .as_ref()
            .unwrap_or(&json!({"status":"unknown","code":"connection_lost"})),
    );
}
pub fn controller(target: crate::Target, op: &str, arg: &str, start: Instant, reply: &Value) {
    record(
        "controller",
        if target == crate::Target::Private {
            "private"
        } else {
            "personal"
        },
        if op == "app" { arg } else { op },
        start,
        reply,
    );
    sample("controller", None);
}
