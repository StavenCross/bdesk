//! Only tabs visible to the connected provider. Positions are observation data.
use super::*;

#[test]
fn listing_pages_are_scoped_and_crashes_never_create_a_new_target() {
    let response = |body: &str| json!({"content":[{"text":format!("### Result\n{body}")}]});
    let rows = (0..12)
        .map(|i| {
            format!(
                "- {i}:{} [Same](https://example.org/?query)",
                if i == 11 { " (current)" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        current("- 0: [Example: (current) [part]](about:blank)\n- 1: (current) [](about:blank)"),
        Ok(1)
    );
    let first = list(&response(&rows), "a", "start").unwrap();
    assert_eq!(first["current"], 11);
    assert_eq!(first["count"], 12);
    assert!(!first.to_string().contains("query"));
    let cursor = first["next"].as_str().unwrap();
    let last = list(&response(&rows), "a", cursor).unwrap();
    assert_eq!(last["tabs"][0]["index"], 10);
    assert!(last["next"].is_null());
    assert!(list(&response(&rows), "b", cursor).is_err());
    assert!(list(&response(&rows.replace("Same", "New")), "a", cursor).is_err());
    assert!(
        list(
            &response("- 0: (current) [Same](about:blank) [crashed]"),
            "a",
            "start"
        )
        .is_err()
    );
    assert!(
        list(
            &response("- 0: (current) [Same](about:blank)\n- 1: (current) [](about:blank)"),
            "a",
            "start"
        )
        .is_err()
    );
}

const CHANGED: (&str, &str) = ("refused", "browser_target_changed");

// The locked provider renders one Markdown row per tab. Never return the
// address, which can carry search terms and other unrequested page data.
fn row_body(row: &str, index: usize) -> Result<&str> {
    row.strip_prefix("- ")
        .and_then(|s| s.split_once(": "))
        .filter(|(number, _)| number.parse::<usize>() == Ok(index))
        .map(|(_, rest)| rest)
        .ok_or(CHANGED)
}

pub(super) fn current(body: &str) -> Result<usize> {
    let mut selected = None;
    for (i, row) in body.lines().enumerate() {
        let rest = row_body(row, i)?;
        if !rest.starts_with("(current) [") {
            continue;
        }
        if selected.replace(i).is_some() {
            return Err(CHANGED);
        }
        if row.ends_with(") [crashed]") {
            return Err(("refused", "browser_tab_crashed"));
        }
    }
    selected.ok_or(CHANGED)
}

pub(super) fn list(reply: &Value, reference: &str, cursor: &str) -> Result<Value> {
    let body = page::section(reply, "Result").ok_or(LOST)?;
    let selected = current(body)?;
    let (start, digest) = page::position("tabs", reference, body, cursor)?;
    let count = body.lines().count();
    if start >= count {
        return Err(("refused", "stale_read_cursor"));
    }
    let mut tabs = vec![];
    for (i, row) in body.lines().enumerate().skip(start).take(10) {
        let rest = row_body(row, i)?;
        let (title, _) = rest
            .strip_prefix("(current) ")
            .unwrap_or(rest)
            .strip_prefix('[')
            .and_then(|s| s.split_once("]("))
            .ok_or(LOST)?;
        let title: String = title.chars().filter(|c| !c.is_control()).take(96).collect();
        tabs.push(json!({"index":i,"title":title,"crashed":row.ends_with(") [crashed]")}));
    }
    let end = start + tabs.len();
    let next = (end < count).then(|| format!("{end}.{digest}"));
    Ok(json!({"scope":"task","tabs":tabs,"count":count,"current":selected,"next":next}))
}

impl Task {
    // In the pinned provider "list" creates a blank page when the last tab
    // disappears. A minimal wait uses the current page only and drains the
    // same closure event. Its duration is not a readiness guarantee.
    pub(super) fn verify(&mut self) -> Result<()> {
        self.provider
            .call("browser_wait_for", json!({"time":0.001}))?;
        Ok(())
    }

    // The pinned fork checks the Chrome window before returning a sibling.
    pub(super) fn new_tab(&mut self, url: &str) -> Result<Value> {
        self.verify()?;
        let reference = nonce().map_err(|_| OFF)?;
        let reply = self
            .provider
            .call("browser_tabs", json!({"action":"new","url":url}))?;
        let selected = current(page::section(&reply, "Result").ok_or(LOST)?).map_err(|_| LOST)?;
        self.fields.clear();
        self.reference = reference;
        Ok(
            json!({"ref":self.reference,"current":selected,"placement":"same_window","observation_required":true}),
        )
    }
}
