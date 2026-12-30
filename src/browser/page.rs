//! Parse only the pinned provider's top-level result and page metadata.
use super::*;

#[test]
fn blank_must_be_the_only_tab() {
    let tabs = |body: &str| json!({"content":[{"type":"text","text":format!("### Result\n{body}\n### Page\n- Page URL: about:blank")}]});
    assert!(single(
        &tabs("- 0: (current) [](about:blank)"),
        Some("about:blank")
    ));
    assert!(!single(
        &tabs("- 0: (current) [](about:blank)\n- 1: [](about:blank)"),
        Some("about:blank")
    ));
    assert!(!single(
        &tabs("- 0: (current) [about:blank](https://example.org/)"),
        Some("about:blank")
    ));
}
pub(super) fn section<'a>(reply: &'a Value, key: &str) -> Option<&'a str> {
    // The pinned provider emits one text block. Only a line boundary
    // separates sections. Inline Markdown can occur in prose and JSON.
    let [item] = reply["content"].as_array()?.as_slice() else {
        return None;
    };
    let mut values = item["text"]
        .as_str()?
        .strip_prefix("### ")?
        .split("\n### ")
        .filter_map(|s| s.split_once('\n'))
        .filter(|(label, _)| {
            *label == key
                || (key == "Snapshot"
                    && label
                        .strip_prefix("Snapshot r")
                        .is_some_and(|r| r.parse::<u64>().is_ok()))
        });
    let (_, body) = values.next()?;
    if values.next().is_some() {
        return None;
    }
    Some(body.trim())
}
pub(super) fn single(reply: &Value, expected: Option<&str>) -> bool {
    let Some(body) = section(reply, "Result") else {
        return false;
    };
    body.lines().count() == 1
        && body.starts_with("- 0: (current) [")
        && body.ends_with(')')
        && expected.is_none_or(|url| body.ends_with(&format!("]({url})")))
        && body.matches("](").count() == 1
}

pub(super) fn validate(url: &str) -> Result<()> {
    // One absolute address per command. Chrome handles scheme support.
    if url.len() <= 2048
        && !url.chars().any(char::is_control)
        && url.split_once(':').is_some_and(|(scheme, rest)| {
            !rest.is_empty()
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
        })
    {
        return Ok(());
    }
    Err(("refused", "invalid_command"))
}

pub(super) fn closed(reply: &Value) -> bool {
    section(reply, "Events").is_some_and(|s| {
        s.lines()
            .any(|l| l.starts_with("- Current tab was closed:"))
    })
}

pub(super) fn verified(response: &Value) -> Result<(&str, &str)> {
    let page = section(response, "Page").ok_or(LOST)?;
    let snapshot = section(response, "Snapshot").ok_or(("unavailable", "snapshot_missing"))?;
    Ok((page, snapshot))
}
pub(super) fn summary(response: &Value) -> Result<Value> {
    let (page, snapshot) = verified(response)?;
    let safe = |s: &&str| s.len() <= 240 && !s.chars().any(char::is_control);
    let title = page
        .lines()
        .nth(1)
        .and_then(|l| l.strip_prefix("- Page Title: "))
        .filter(safe);
    let labels = |role: &str| {
        snapshot
            .lines()
            .filter_map(|line| {
                line.trim_start()
                    .strip_prefix(role)?
                    .split_once("\" [")
                    .map(|v| v.0)
            })
            .filter(safe)
            .take(10)
            .collect::<Vec<_>>()
    };
    Ok(
        json!({"title":title,"headings":labels("- heading \""),"links":labels("- link \""),"model_images":0}),
    )
}

#[test]
fn summary_accepts_provider_page_metadata() {
    let response = json!({"content":[{"text":"### Page\n- Page URL: https://example.org/\n### Snapshot r1\n- heading \"Example\" [level=1]"}]});
    assert_eq!(summary(&response).unwrap()["headings"][0], "Example");
}

#[test]
fn ordinary_addresses_pass_through_without_a_site_policy() {
    for url in [
        "http://localhost:8080/find?q=a%20b#results",
        "https://example.org/@user?x=1&y=2",
        "about:blank",
    ] {
        assert_eq!(validate(url), Ok(()));
    }
    for bad in [
        "",
        "/relative",
        "https://example.org/\nsecond",
        &"a".repeat(2049),
    ] {
        assert!(validate(bad).is_err())
    }
}

#[test]
fn reading_is_bounded_and_cannot_mix_revisions_or_tasks() {
    let page = |body: &str| json!({"content":[{"text":format!("### Page\n- Page URL: https://example.org/\n### Snapshot r1\n{body}")}]});
    let text = "Mixed ✓🚀 paragraphs ".repeat(275);
    let body = format!(
        "- paragraph [ref=e2]: {text}\n- textbox [ref=e3]: excluded\n  - text: excluded\n- paragraph: End"
    );
    let reply = page(&body);
    let first = read(&reply, "task", "start").unwrap();
    let next = first["next"].as_str().unwrap();
    assert!(first["text"].as_str().unwrap().len() <= 2048);
    assert!(read(&reply, "other", next).is_err());
    assert!(read(&page(&body.replace("End", "Changed")), "task", next).is_err());
    let mut all = String::new();
    let mut part = first;
    for _ in 0..10 {
        all.push_str(part["text"].as_str().unwrap());
        let Some(cursor) = part["next"].as_str() else {
            break;
        };
        part = read(&reply, "task", cursor).unwrap();
    }
    assert_eq!(all, format!("{}\nEnd", text.trim_end()));
    assert!(read(&page("- textbox: excluded"), "task", "start").is_err());
}

// Keep form values, link destinations and provider metadata out of the
// reading surface. Content is untrusted even when its role is static.
fn prose(snapshot: &str) -> String {
    let mut skip = None;
    let mut text = String::new();
    for raw in snapshot.lines() {
        let line = raw.trim_start();
        let depth = raw.len() - line.len();
        if skip.is_some_and(|level| depth > level) {
            continue;
        }
        skip = None;
        let Some(item) = line.strip_prefix("- ") else {
            continue;
        };
        let role = item.split([' ', ':']).next().unwrap_or_default();
        if matches!(
            role,
            "textbox" | "searchbox" | "combobox" | "spinbutton" | "listbox" | "iframe" | "code"
        ) {
            skip = Some(depth);
            continue;
        }
        if !matches!(
            role,
            "paragraph" | "listitem" | "text" | "cell" | "blockquote"
        ) {
            continue;
        }
        let Some((label, body)) = item.split_once(": ") else {
            continue;
        };
        let body = body.trim();
        if label.contains('"') || body.is_empty() || body.chars().any(char::is_control) {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(body);
    }
    text
}

// Bind continuations to one observation kind, task and fresh result. Only
// the cursor is needed to continue. No cached page contents are needed.
pub(super) fn position(
    kind: &str,
    reference: &str,
    content: &str,
    cursor: &str,
) -> Result<(usize, String)> {
    use sha2::{Digest, Sha256};
    let digest = format!(
        "{:x}",
        Sha256::new()
            .chain_update(kind)
            .chain_update(reference)
            .chain_update(content)
            .finalize()
    );
    let start = if cursor == "start" {
        0
    } else {
        cursor
            .split_once('.')
            .filter(|(_, stamp)| *stamp == digest)
            .and_then(|(position, _)| position.parse::<usize>().ok())
            .ok_or(("refused", "stale_read_cursor"))?
    };
    Ok((start, digest))
}

pub(super) fn read(response: &Value, reference: &str, cursor: &str) -> Result<Value> {
    let (_, snapshot) = verified(response)?;
    let text = prose(snapshot);
    if text.is_empty() {
        return Err(("unavailable", "page_text_unavailable"));
    }
    let (start, digest) = position("text", reference, &text, cursor)?;
    if start >= text.len() || !text.is_char_boundary(start) {
        return Err(("refused", "stale_read_cursor"));
    }
    let end = text.floor_char_boundary((start + 2048).min(text.len()));
    let next = (end < text.len()).then(|| format!("{end}.{digest}"));
    Ok(json!({"text":&text[start..end],"next":next,"model_images":0}))
}

#[test]
fn only_top_level_section_headers_split_provider_data() {
    let response = |text| json!({"content":[{"type":"text","text":text}]});
    let body = "- paragraph: Before ### Snapshot r2 after\n- paragraph: Last";
    let result = response(format!("### Snapshot r1\n{body}\n### Events\nignored"));
    assert_eq!(section(&result, "Snapshot"), Some(body));
    for text in [
        "Result\nunmarked",
        "### Result\none\n### Result\ntwo",
        "prefix ### Result\ninline",
    ] {
        assert_eq!(section(&response(text.to_owned()), "Result"), None);
    }
    let multi = response(
        "### Result\n- 0: (current) [](about:blank)### suffix\n- 1: [](about:blank)".to_owned(),
    );
    assert!(!single(&multi, Some("about:blank")));
    let title = response("### Result\n- 0: (current) [Using ### headings](about:blank)".to_owned());
    assert!(single(&title, Some("about:blank")));
    let mut extra = title.clone();
    extra["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"text":"unmarked additional result"}));
    assert!(!single(&extra, Some("about:blank")));
}
