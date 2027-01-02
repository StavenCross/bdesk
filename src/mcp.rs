//! Stdio adapter. No network listener, ambient session selection or separate
//! desktop policy. Each tool calls the corresponding Rust operation.
use crate::{envelope, workspace::service};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    process::ExitCode,
};

struct Tool(&'static str, &'static str, &'static [&'static str]);
mod browser_tools;
mod compact;
mod tools;
fn catalog_tools() -> impl Iterator<Item = &'static Tool> {
    tools::TOOLS.iter().chain(browser_tools::BROWSER)
}
mod response;
mod tool;
#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    New,
    Handshaking,
    Ready,
}
fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
// Route entry edits without copying caller-supplied text or changing focus.
fn edit_hint(tool: &str, args: &Value, compact: bool) -> Option<String> {
    let scope = match tool {
        "private_app" => "private",
        "personal_app" => "personal",
        _ => return None,
    };
    let op = args["action"].as_str()?;
    let field = match op {
        "select" => "range",
        "type" | "insert" | "append" => "text",
        _ => return None,
    };
    let route = if compact {
        format!("{scope}_desktop with action {op},")
    } else {
        format!("{scope}_{op} with")
    };
    Some(format!("Use {route} a fresh entry ref and {field}."))
}
fn handle(phase: &mut Phase, msg: Value, compact: bool) -> Option<Value> {
    let id = &msg["id"];
    let method = msg["method"].as_str().unwrap_or("");
    if msg["jsonrpc"] != "2.0" || method.is_empty() {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    if msg.get("id").is_none() {
        if method == "notifications/initialized" && *phase == Phase::Handshaking {
            *phase = Phase::Ready
        }
        return None;
    }
    if !id.is_string() && !id.is_i64() {
        return Some(error(&Value::Null, -32600, "Invalid request id"));
    }
    let params = &msg["params"];
    #[cfg(feature = "diagnostics")]
    let started = crate::diagnostics::begin(None);
    let result = match method {
        "ping" => json!({}),
        "initialize" if *phase == Phase::New => {
            *phase = Phase::Handshaking;
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26"))
                .unwrap_or("2025-06-18");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
               "instructions":crate::guide::SEARCH,"serverInfo":{"name":"bdesk","title":bdesk::package::LABEL,"edition":bdesk::package::EDITION,"version":env!("CARGO_PKG_VERSION")}})
        }
        _ if *phase != Phase::Ready => return Some(error(id, -32002, "Initialize first")),
        "tools/list" if compact => crate::guidance::skill::catalog(compact::catalog()),
        "tools/list" => {
            let mut tools = catalog_tools()
                .map(|tool| {
                    let mut schema = tool.schema();
                    if tool.0.starts_with("browser_") {
                        schema["description"] = json!(format!("Personal Chrome only. {}", tool.1));
                    }
                    schema
                })
                .collect::<Vec<_>>();
            for tool in catalog_tools().filter(|t| t.private_browser()) {
                let mut schema = tool.schema();
                schema["name"] = json!(format!("private_{}", tool.0));
                let description = if tool.0 == "browser_open" {
                    "Start one task tab at an absolute URL."
                } else {
                    tool.1
                };
                schema["description"] = json!(format!(
                    "Private Chrome only. Requires private_checkout and private_chrome. {description}"
                ));
                tools.push(schema);
            }
            crate::guidance::skill::catalog(tools)
        }
        "tools/call" if bdesk::package::superseded() => {
            return Some(error(id, -32002, "Restart Bdesk after changing packages"));
        }
        "tools/call" => {
            let requested = params["name"].as_str().unwrap_or_default();
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            let answer = if compact {
                compact::call(requested, args.clone())
            } else {
                let private = requested.starts_with("private_browser_");
                let name = if private {
                    &requested["private_".len()..]
                } else {
                    requested
                };
                catalog_tools()
                    .find(|tool| name == tool.0 && (!private || tool.private_browser()))
                    .and_then(|tool| tool.run(args, private))
            };
            let Some(answer) = answer else {
                let hint = edit_hint(requested, args, compact);
                return Some(error(
                    id,
                    -32602,
                    hint.as_deref()
                        .unwrap_or("Unknown tool or invalid arguments"),
                ));
            };
            answer
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    #[cfg(feature = "diagnostics")]
    {
        // Grouped calls carry the operation separately from the desktop.
        // Only the fixed category in record() may reach the event stream.
        let tool = params["name"].as_str().unwrap_or(method);
        let op = match tool {
            "private_desktop" | "personal_desktop" | "private_app" | "personal_app" => {
                params["arguments"]["action"].as_str().unwrap_or(tool)
            }
            _ => tool,
        };
        crate::diagnostics::record(
            "mcp",
            crate::diagnostics::desktop(tool.split('_').next().unwrap_or_default()),
            op,
            started,
            &result,
        );
    }
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve(compact: bool) -> ExitCode {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut phase = Phase::New;
    loop {
        let mut line = Vec::new();
        match input
            .by_ref()
            .take(1024 * 1024)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => return ExitCode::SUCCESS,
            Ok(_) if line.last() == Some(&b'\n') => {}
            _ => return ExitCode::FAILURE,
        }
        let response = match serde_json::from_slice(&line) {
            Ok(msg) => handle(&mut phase, msg, compact),
            Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
        };
        if let Some(response) = response
            && (writeln!(output, "{response}").is_err() || output.flush().is_err())
        {
            if let Ok(request) = serde_json::from_slice::<Value>(&line)
                && matches!(
                    request["params"]["name"].as_str(),
                    Some(
                        "browser_call"
                            | "private_browser_call"
                            | "private_browser"
                            | "personal_browser"
                    )
                )
                && let Some(text) = response["result"]["content"][0]["text"].as_str()
                && let Ok(answer) = serde_json::from_str(text)
            {
                crate::browser::task::discard_artifact(&answer);
            }
            return ExitCode::FAILURE;
        }
    }
}
