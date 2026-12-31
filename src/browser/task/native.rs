//! Discover provider capabilities lazily, including explicit host execution. Bdesk still owns the connection and selected tab.
mod files;
mod output;
use super::*;
pub(super) use output::compact;
pub(in crate::browser) use output::failure;

pub(in crate::browser) fn reading(name: &str) -> bool {
    matches!(
        name,
        "browser_snapshot"
            | "browser_find"
            | "browser_wait_for"
            | "browser_console_messages"
            | "browser_network_request"
            | "browser_network_requests"
    )
}
fn supported(name: &str) -> bool {
    name.starts_with("browser_")
        // Context-wide recording and the detached dashboard outlive page control.
        && !matches!(name, "browser_close" | "browser_tabs" | "browser_navigate"
            | "browser_annotate" | "browser_resume"
            | "browser_start_tracing" | "browser_stop_tracing"
            | "browser_start_recording" | "browser_stop_recording"
            | "browser_start_video" | "browser_stop_video"
            | "browser_video_chapter" | "browser_video_hide_actions" | "browser_video_show_actions")
}

pub(super) fn arguments(name: &str, body: &str) -> Result<Value> {
    if !supported(name) {
        return Err(("refused", "browser_tool_unavailable"));
    }
    if body.len() > 8192 {
        return Err(BAD);
    }
    let args: Value = serde_json::from_str(body).map_err(|_| BAD)?;
    if !args.is_object() || (name != "browser_run_code_unsafe" && args.get("filename").is_some()) {
        return Err(BAD);
    }
    if name == "browser_network_request" && args.get("part").is_some() {
        return Err(("refused", "browser_summary_only"));
    }
    Ok(args)
}

impl Task {
    pub(super) fn native(&mut self, op: &str, args: &[String]) -> Result<Value> {
        let name = args.first().map_or("", String::as_str);
        if let Some(check) = &self.provider.guard {
            check()?;
        }
        if self.provider.catalog.is_none() {
            let catalog = self.provider.request("tools/list", json!({}))?;
            self.provider.check_after_dispatch()?;
            let mut tools = catalog["tools"].as_array().ok_or(LOST)?.clone();
            tools.retain(|t| t["name"].as_str().is_some_and(supported));
            self.provider.catalog = Some(tools);
        }
        let tools = self.provider.catalog.as_ref().ok_or(LOST)?;
        if op == "tools" {
            return Ok(json!({"tools":tools.iter().map(|t| &t["name"]).collect::<Vec<_>>()}));
        }
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .ok_or(("refused", "browser_tool_unavailable"))?;
        if op == "describe" {
            let mut tool = tool.clone();
            if name != "browser_run_code_unsafe"
                && let Some(props) = tool["inputSchema"]["properties"].as_object_mut()
            {
                props.remove("filename");
                if name == "browser_network_request" {
                    props.remove("part");
                }
            }
            match name {
                "browser_network_request" | "browser_network_requests" => {
                    tool["description"] = json!(
                        "Request metadata only. Index, method, origin and status. No headers, URL paths or bodies."
                    )
                }
                "browser_console_messages" => {
                    tool["description"] = json!("Console counts only. Raw page logs are omitted.")
                }
                _ => {}
            }
            return Ok(tool);
        }
        let mut params = arguments(name, &args[1])?;
        self.verify()?;
        if matches!(name, "browser_file_upload" | "browser_drop") {
            files::stage(&self.provider, &mut params)?;
        }
        if name == "browser_run_code_unsafe"
            && let Some(source) = params.get("filename")
        {
            let mut input = json!({"paths":[source]});
            files::stage(&self.provider, &mut input)?;
            params["filename"] = input["paths"][0].take();
        }
        self.fields.clear();
        if matches!(name, "browser_take_screenshot" | "browser_pdf_save") {
            return files::capture(&mut self.provider, name, params, &self.reference);
        }
        let count = params["paths"].as_array().map(Vec::len);
        let reply = self.provider.call(name, params)?;
        let mut out = compact(name, &self.reference, &reply);
        if matches!(name, "browser_file_upload" | "browser_drop") {
            out["files_selected"] = json!(count.unwrap_or(0));
            out["cancelled"] = json!(name == "browser_file_upload" && count.is_none());
        }
        Ok(out)
    }
}
