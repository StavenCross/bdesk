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
impl Tool {
    fn private_browser(&self) -> bool {
        self.0.starts_with("browser_") && self.0 != "browser_attach"
    }
    fn app(&self) -> bool {
        matches!(self.0, "private_app" | "personal_app")
    }
    fn optional_argument(&self) -> Option<(&'static str, usize)> {
        match self.0 {
            "browser_links" | "browser_tabs" | "browser_windows" => Some(("cursor", 80)),
            "browser_attach" => Some(("url", 2048)),
            _ => None,
        }
    }
    fn allows_empty(&self, key: &str) -> bool {
        matches!(self.0, "private_type" | "personal_type" | "browser_fill") && key == "text"
    }
    fn schema(&self) -> Value {
        let mut fields = json!({});
        for key in self.2 {
            fields[*key] = json!({"type":"string","minLength":usize::from(!self.allows_empty(key))})
        }
        if self.0 == "browser_call" {
            fields["arguments"] = json!({"type":"object"});
        }
        if self.app() {
            for key in ["role", "name", "range"] {
                fields[key] = json!({"type":"string","minLength":1});
            }
        }
        if let Some((key, max)) = self.optional_argument() {
            fields[key] = json!({"type":"string","minLength":1,"maxLength":max});
        }
        json!({"name":self.0,"description":self.1,"inputSchema":{"type":"object","properties":fields,
            "required":self.2,"additionalProperties":false}})
    }
    fn run(&self, args: &Value, private_browser: bool) -> Option<Value> {
        let optional = self
            .optional_argument()
            .filter(|(key, _)| args.get(*key).is_some());
        let filters = self.app()
            && matches!(
                args["action"].as_str(),
                Some("controls" | "focused" | "wait")
            );
        let ranged = self.app() && args["action"] == "read" && args.get("range").is_some();
        let extra = if filters {
            ["role", "name"]
                .iter()
                .filter(|k| args.get(**k).is_some())
                .count()
        } else {
            usize::from(ranged)
        };
        if args.as_object()?.len() != self.2.len() + usize::from(optional.is_some()) + extra {
            return None;
        }
        let body = args
            .get("arguments")
            .filter(|v| v.is_object())
            .map(Value::to_string);
        let mut values = self
            .2
            .iter()
            .map(|k| {
                if *k == "arguments" {
                    return body.as_deref();
                }
                args[*k]
                    .as_str()
                    .filter(|s| !s.is_empty() || self.allows_empty(k))
            })
            .collect::<Option<Vec<_>>>()?;
        if let Some((key, max)) = optional {
            values.push(
                args[key]
                    .as_str()
                    .filter(|s| (1..=max).contains(&s.len()))?,
            );
        }
        let operation = self
            .0
            .split_once('_')
            .map(|(scope, op)| (scope, if op == "new_x11" { "new-x11" } else { op }));
        let desktop = if self.0 == "personal_app" {
            service::Target::Personal
        } else {
            service::Target::Private
        };
        let result = match self.0 {
            _ if ranged => service::call(
                desktop,
                &["app", "read", values[1], args["range"].as_str()?],
            ),
            _ if extra > 0 => {
                let role = match args.get("role") {
                    Some(v) => v.as_str()?,
                    None => "*",
                };
                let mut query = vec!["app", values[0], values[1], role];
                if let Some(name) = args.get("name") {
                    query.push(name.as_str()?);
                }
                service::call(desktop, &query)
            }
            name if private_browser => {
                crate::browser::task::invoke_private(name.strip_prefix("browser_")?, &values)
            }
            "health" => Ok(crate::health::report()),
            "personal_probe" => crate::personal::probe(),
            "browser_check" => crate::browser::check(),
            name if name.starts_with("browser_") => {
                crate::browser::task::invoke(name.strip_prefix("browser_")?, &values)
            }
            _ => {
                let (prefix, op) = operation?;
                let target = match prefix {
                    "private" => service::Target::Private,
                    "personal" => service::Target::Personal,
                    _ => return None,
                };
                let mut action = vec![op];
                if let Some(arg) = values.first() {
                    action.push(*arg)
                }
                service::invoke(
                    target,
                    &action,
                    values.get(1).copied().unwrap_or("").to_owned(),
                )
            }
        };
        let mut answer = envelope(result);
        if let Some((scope, op)) = operation {
            let words = ["private", scope, op];
            let app = [scope, op, values.first().copied().unwrap_or_default()];
            answer = crate::guidance::explain(
                answer,
                if op == "app" {
                    &app
                } else if private_browser {
                    &words
                } else {
                    &words[1..]
                },
            );
        }
        if self.0.ends_with("_screenshot") && answer["status"] == "verified" {
            let image = answer["data"].as_object_mut()?.remove("png")?;
            return Some(
                json!({"content":[{"type":"text","text":answer["data"].to_string()},{"type":"image","mimeType":"image/png","data":image}],"isError":false}),
            );
        }
        if self.0 == "private_crop"
            && answer["status"] == "verified"
            && answer["data"]["png"].is_string()
        {
            return Some(
                json!({"content":[{"type":"image","mimeType":"image/png","data":answer["data"]["png"].take()}],"isError":false}),
            );
        }
        Some(
            json!({"content":[{"type":"text","text":answer.to_string()}],"isError":answer["status"]!="verified"}),
        )
    }
}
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
    let result = match method {
        "ping" => json!({}),
        "initialize" if *phase == Phase::New => {
            *phase = Phase::Handshaking;
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26"))
                .unwrap_or("2025-06-18");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
               "serverInfo":{"name":"bdesk","version":env!("CARGO_PKG_VERSION")}})
        }
        _ if *phase != Phase::Ready => return Some(error(id, -32002, "Initialize first")),
        "tools/list" if compact => json!({"tools":compact::catalog()}),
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
            json!({"tools":tools})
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
                return Some(error(id, -32602, "Unknown tool or invalid arguments"));
            };
            answer
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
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
            return ExitCode::FAILURE;
        }
    }
}
