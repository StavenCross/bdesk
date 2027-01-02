//! Shared argument handling for compact and expanded catalogs.
use super::*;
impl Tool {
    pub(super) fn private_browser(&self) -> bool {
        self.0.starts_with("browser_") && self.0 != "browser_attach"
    }
    pub(super) fn app(&self) -> bool {
        matches!(self.0, "private_app" | "personal_app")
    }
    pub(super) fn optional_argument(&self) -> Option<(&'static str, usize)> {
        match self.0 {
            "plugin_call" => Some(("desktop", 5)),
            "plugin_list" => Some(("app", 180)),
            "browser_links" | "browser_tabs" | "browser_windows" => Some(("cursor", 80)),
            "browser_attach" => Some(("url", 2048)),
            _ => None,
        }
    }
    fn allows_empty(&self, key: &str) -> bool {
        matches!(self.0, "private_type" | "personal_type" | "browser_fill") && key == "text"
    }
    pub(super) fn schema(&self) -> Value {
        let mut fields = json!({});
        for key in self.2 {
            fields[*key] = json!({"type":"string","minLength":usize::from(!self.allows_empty(key))})
        }
        if matches!(self.0, "browser_call" | "plugin_call") {
            fields["arguments"] = json!({"type":"object"});
        }
        if self.0 == "map" {
            fields = json!({"action":{"type":"string","enum":["list","info","search","branch","enable","disable","clear","clear-all"]},"full":{"type":"boolean"},"id":{"type":"string"},"query":{"type":"string"},"offset":{"type":"integer","minimum":0}});
        }
        if self.0 == "guide" {
            fields = crate::guide::fields();
        }
        if self.0 == "recipe" {
            fields = json!({"action":{"type":"string","description":"list, describe or run"},"id":{"type":"string"},"search":{"type":"string"},"arguments":{"type":"object"},"desktop":{"enum":["agent","human"],"type":"string"}});
        }
        if self.app() {
            fields["text"] = json!({"type":"string","description":"Standalone entry edits use desktop tools with ref. For keys (printable US ASCII) or paste (replaces clipboard and sends Ctrl+V once). Focus target first, inspect after dispatch."});
            fields["steps"] = json!({"type":"array","minItems":1,"maxItems":12,"items":{"type":"object","required":["action"]},"description":"For embedded documents start with action web. All steps then use web controls. Queries web/controls/wait allow compact and case-insensitive search instead of name. For name_truncated use a unique search then inspect with target previous. Other actions include press, invoke (exact advertised name in value), hover, click, double-click, right-click, scroll-up, scroll-down, focus, read, inspect, expand, collapse, choose, type/append/insert (text), focused keys/paste (text without selector, paste replaces clipboard), or private shortcut (keys). Select by exact role and/or name, or target previous after a unique web/controls/wait. Optional check {role,name} waits for one visible match after input. Only final result returned. Follow data.next and retry_from. Restore web before resuming embedded steps."});
            fields["plans"] = json!({"type":"array","minItems":1,"maxItems":20,
                "items":{"type":"array","minItems":1,"maxItems":12,"items":{"type":"object","required":["action"]}},
                "description":"Instead of steps, batch independent Plans on one target. Each array follows steps. Ordered data.results contains each final result. Stops at failed_plan. Shared 18 seconds."});
            fields["compact"] = json!({"type":"boolean"});
            for key in ["role", "name", "range", "value", "offset", "path", "search"] {
                fields[key] = json!({"type":"string","minLength":1});
            }
        }
        if let Some((key, max)) = self.optional_argument() {
            fields[key] = json!({"type":"string","minLength":1,"maxLength":max});
        }
        if self.0 == "plugin_call" {
            fields["desktop"]["enum"] = json!(["agent", "human"]);
        }
        let description = if self.app() {
            format!(
                "Prefer action plan with target and either plans for multiple predictable results or steps for one, e.g. [{{\"action\":\"type\",\"name\":\"Query\",\"text\":\"Blue\"}},{{\"action\":\"press\",\"name\":\"Apply\"}}]. {}",
                self.1
            )
        } else {
            self.1.to_owned()
        };
        json!({"name":self.0,"description":description,"inputSchema":{"type":"object","properties":fields,
            "required":self.2,"additionalProperties":false}})
    }
    pub(super) fn run(&self, args: &Value, private_browser: bool) -> Option<Value> {
        if matches!(self.0, "map" | "guide" | "recipe") {
            let mut answer = envelope(match self.0 {
                "map" => crate::map::run(args),
                "guide" => crate::guide::run(args),
                _ => crate::plugin::recipe::mcp(args)?,
            });
            crate::guidance::skill::annotate(
                &mut answer,
                &[self.0, args["action"].as_str().unwrap_or_default()],
            );
            return Self::format_response(self.0, answer);
        }
        let optional = self
            .optional_argument()
            .filter(|(key, _)| args.get(*key).is_some());
        let filters = self.app()
            && matches!(
                args["action"].as_str(),
                Some("controls" | "focused" | "wait" | "web" | "tree" | "web-tree")
            );
        let setting = self.app() && matches!(args["action"].as_str(), Some("set-value" | "invoke"));
        let detail = self.app() && args["action"] == "inspect" && args.get("offset").is_some();
        let ranged = self.app() && args["action"] == "read" && args.get("range").is_some();
        let plan = self.app() && args["action"] == "plan";
        let entry = self.app() && matches!(args["action"].as_str(), Some("keys" | "paste"));
        let extra = if plan || entry {
            1
        } else if filters {
            ["role", "name", "offset", "path", "search", "compact"]
                .iter()
                .filter(|k| args.get(**k).is_some())
                .count()
        } else {
            usize::from(ranged || setting || detail)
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
            _ if entry => service::invoke(
                desktop,
                &[values[0], values[1]],
                args["text"].as_str()?.to_owned(),
            ),
            _ if plan => service::invoke(
                desktop,
                &["plan", values[1]],
                if let Some(plans) = args.get("plans") {
                    json!({"plans":plans.as_array()?}).to_string()
                } else {
                    serde_json::to_string(args.get("steps")?.as_array()?).ok()?
                },
            ),
            _ if detail => service::call(
                desktop,
                &[
                    "app",
                    "inspect",
                    values[1],
                    "--offset",
                    args["offset"].as_str()?,
                ],
            ),
            _ if setting => service::call(
                desktop,
                &["app", values[0], values[1], args["value"].as_str()?],
            ),
            _ if ranged => service::call(
                desktop,
                &["app", "read", values[1], args["range"].as_str()?],
            ),
            _ if extra > 0 => {
                let role = match args.get("role") {
                    Some(v) => v.as_str()?,
                    None => "*",
                };
                let mut query = vec!["app", values[0], values[1]];
                if let Some(v) = args.get("compact")
                    && v.as_bool()?
                {
                    query.push("--compact");
                }
                query.push(role);
                if let Some(name) = args.get("name") {
                    query.extend(["--name", name.as_str()?]);
                }
                if let Some(search) = args.get("search") {
                    query.extend(["--search", search.as_str()?]);
                }
                if let Some(path) = args.get("path") {
                    query.extend(["--path", path.as_str()?]);
                }
                if let Some(offset) = args.get("offset") {
                    query.extend(["--offset", offset.as_str()?]);
                }
                service::call(desktop, &query)
            }
            name if private_browser => {
                crate::browser::task::invoke_private(name.strip_prefix("browser_")?, &values)
            }
            "plugin_list" => crate::plugin::list(values.first().copied()),
            "plugin_describe" => crate::plugin::describe(values[0]),
            "plugin_call" => crate::plugin::call(
                values[0],
                values[1],
                &args["arguments"],
                values.get(3).copied(),
                true,
            ),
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
        Self::format_response(self.0, answer)
    }
}

#[test]
fn app_tools_teach_batching_without_a_new_tool() {
    for name in ["private_app", "personal_app"] {
        let schema = catalog_tools().find(|t| t.0 == name).unwrap().schema();
        assert_eq!(
            schema["inputSchema"]["properties"]["text"]["type"],
            "string"
        );
        assert!(schema["description"].as_str().unwrap().contains("plan"));
        let steps = &schema["inputSchema"]["properties"]["steps"];
        assert_eq!(steps["maxItems"], 12);
        let plans = &schema["inputSchema"]["properties"]["plans"];
        assert_eq!(plans["maxItems"], 20);
        assert_eq!(plans["items"]["maxItems"], 12);
        for op in [
            "invoke",
            "hover",
            "click",
            "double-click",
            "right-click",
            "scroll-up",
            "scroll-down",
        ] {
            assert!(steps["description"].as_str().unwrap().contains(op));
        }
    }
}
