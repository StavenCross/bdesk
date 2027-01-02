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
mod detail;
#[cfg(test)]
use detail::category;
use detail::operation;
pub fn record(
    source: &'static str,
    desktop: &'static str,
    op: &str,
    start: Instant,
    reply: &Value,
) {
    emit(
        operation(source, desktop, op, start, reply),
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
pub fn controller(
    target: crate::Target,
    op: &str,
    arg: &str,
    body: &str,
    start: Instant,
    reply: &Value,
) {
    let mut event = operation(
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
    if op == "plan" {
        detail::plan_actions(&mut event, body);
    }
    emit(event, true);
    sample("controller", None);
}

#[test]
fn separates_actions_and_limits_failure_details() {
    for action in [
        "read",
        "shortcut",
        "press",
        "invoke",
        "click",
        "screenshot",
        "crop",
    ] {
        assert_eq!(category(action), action);
    }
    assert_eq!(category("private_untrusted"), "other");
    assert_eq!(
        operation(
            "controller",
            "private",
            "press",
            Instant::now(),
            &json!({"status":"refused","code":"control_disabled"})
        )["outcome"],
        "control_disabled"
    );
    let reply = json!({"status":"interrupted","code":"control_not_found","data":{
        "completed":2,"failed_step":3,"action":"read","stage":"resolve","effect":"none","reason":"control_not_found","next":"secret"}});
    let event = operation("controller", "private", "plan", Instant::now(), &reply);
    assert_eq!(event["outcome"], "control_not_found");
    assert_eq!(event["completed"], 2);
    assert_eq!(event["failed_step"], 3);
    assert_eq!(event["action"], "read");
    assert!(!event.to_string().contains("secret"));
    let mcp = json!({"content":[{"type":"text","text":reply.to_string()}],"isError":true});
    assert_eq!(
        operation("mcp", "private", "plan", Instant::now(), &mcp)["outcome"],
        "control_not_found"
    );
}
