//! Keep native content for existing clients. Limit large observations at line
//! boundaries and never put network payloads into routine diagnostic replies.
use super::*;

pub(in crate::browser) fn modal(reply: &Value) -> Option<&'static str> {
    let section = page::section(reply, "Modal state")?;
    if section.ends_with("browser_handle_dialog") {
        Some("browser_handle_dialog")
    } else if section.ends_with("browser_file_upload") {
        Some("browser_file_upload")
    } else {
        None
    }
}
pub(in crate::browser) fn failure(name: &str, reply: &Value) -> (&'static str, &'static str) {
    if let Some(tool) = modal(reply) {
        return (
            "refused",
            if tool == "browser_file_upload" {
                "file_chooser_open"
            } else {
                "dialog_open"
            },
        );
    }
    let error = page::section(reply, "Error").unwrap_or_default();
    if error.contains("related modal state present") {
        return ("refused", "browser_no_modal");
    }
    if error.contains("not found in the current page snapshot") {
        return ("refused", "browser_stale_target");
    }
    if reading(name) {
        return ("refused", "browser_read_failed");
    }
    ("unknown", "browser_action_unconfirmed")
}

fn requests(text: &str) -> Value {
    let mut rows = vec![];
    for line in text.lines() {
        let Some((i, rest)) = line.split_once(" [") else {
            continue;
        };
        let Ok(index) = i
            .trim_start_matches('#')
            .trim_end_matches('.')
            .parse::<u32>()
        else {
            continue;
        };
        let Some((method, target)) = rest.split_once("] ") else {
            continue;
        };
        if method.len() > 20 || !method.bytes().all(|b| b.is_ascii_uppercase()) {
            continue;
        }
        let url = target.split_whitespace().next().unwrap_or_default();
        let origin = url
            .split_once("://")
            .filter(|(scheme, _)| matches!(*scheme, "http" | "https"))
            .map(|(scheme, host)| {
                let host = host
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or_default()
                    .rsplit('@')
                    .next()
                    .unwrap_or_default();
                format!("{scheme}://{host}")
            });
        let status = target
            .split_once(" => [")
            .map(|(_, s)| s)
            .or_else(|| {
                i.starts_with('#')
                    .then(|| {
                        text.lines()
                            .find_map(|s| s.trim().strip_prefix("status:    ["))
                    })
                    .flatten()
            })
            .and_then(|s| s.split_once(']'))
            .map(|(s, _)| s)
            .filter(|s| *s == "FAILED" || s.parse::<u16>().is_ok());
        rows.push(json!({"index":index,"method":method,"origin":origin,"status":status}));
        if i.starts_with('#') {
            break;
        }
    }
    let count = rows.len();
    rows.truncate(40);
    let mut result = json!({"requests":[],"count":count});
    let mut bytes = 0;
    for row in rows {
        bytes += row.to_string().len() + 1;
        if bytes > 10500 {
            break;
        }
        result["requests"].as_array_mut().unwrap().push(row);
    }
    if result["requests"].as_array().unwrap().len() < count {
        result["truncated"] = json!(true);
        result["next"] = json!("Narrow browser_network_requests with filter.");
    }
    result
}
pub(in crate::browser::task) fn compact(name: &str, reference: &str, reply: &Value) -> Value {
    let mut result = match name {
        "browser_network_request" | "browser_network_requests" => {
            requests(page::section(reply, "Result").unwrap_or_default())
        }
        "browser_console_messages" => {
            json!({"summary":page::section(reply,"Result").unwrap_or_default().lines().next().unwrap_or_default().chars().take(160).collect::<String>()})
        }
        _ => json!({"content":reply["content"]}),
    };
    result["ref"] = json!(reference);
    if let Some(tool) = modal(reply) {
        result["next"] = json!(tool);
    }
    if result.to_string().len() <= 12000
        && result["content"]
            .as_array()
            .is_none_or(|a| a.iter().all(|v| v["type"] == "text"))
    {
        return result;
    }
    if matches!(name, "browser_evaluate" | "browser_run_code_unsafe") {
        return json!({"ref":reference,"truncated":true,"content":[],"bytes":reply["content"].to_string().len(),"next":"Inspect effects first. Use a smaller read-only projection of the result."});
    }
    let mut text = String::new();
    let mut budget = 11200;
    for line in reply["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .split_inclusive('\n')
    {
        let cost = json!(line).to_string().len();
        if cost > budget {
            break;
        }
        budget -= cost;
        text.push_str(line);
    }
    let next = if reading(name) {
        "Use browser_find or a scoped browser_snapshot."
    } else {
        "Inspect the effect before another action. Request a smaller result."
    };
    json!({"ref":reference,"content":[{"type":"text","text":text}],"truncated":true,"next":modal(reply).unwrap_or(next)})
}

#[test]
fn missing_network_parts_are_explicit() {
    assert_eq!(
        arguments(
            "browser_network_request",
            r#"{"index":1,"part":"request-body"}"#
        )
        .unwrap_err()
        .1,
        "browser_summary_only"
    );
    assert_eq!(
        arguments("browser_tabs", "{}").unwrap_err().1,
        "browser_tool_unavailable"
    );
}
