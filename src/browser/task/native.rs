//! Forward page interactions only. Bdesk still owns the connection and selected tab.
mod files;
use super::*;

pub(in crate::browser) fn reading(name: &str) -> bool {
    matches!(
        name,
        "browser_snapshot" | "browser_find" | "browser_wait_for"
    )
}
fn supported(name: &str) -> bool {
    reading(name)
        || matches!(
            name,
            "browser_click"
                | "browser_file_upload"
                | "browser_handle_dialog"
                | "browser_drop"
                | "browser_type"
                | "browser_fill_form"
                | "browser_press_key"
                | "browser_select_option"
                | "browser_drag"
                | "browser_hover"
                | "browser_navigate_back"
        )
}

pub(super) fn arguments(name: &str, body: &str) -> Result<Value> {
    if !supported(name) || body.len() > 8192 {
        return Err(BAD);
    }
    let args: Value = serde_json::from_str(body).map_err(|_| BAD)?;
    if !args.is_object() || args.get("filename").is_some() {
        return Err(BAD);
    }
    Ok(args)
}

impl Task {
    pub(super) fn native(&mut self, op: &str, args: &[String]) -> Result<Value> {
        let name = args.first().map_or("", String::as_str);
        if op != "call" {
            if let Some(check) = &self.provider.guard {
                check()?;
            }
            let catalog = self.provider.request("tools/list", json!({}))?;
            self.provider.check_after_dispatch()?;
            let mut tools = catalog["tools"]
                .as_array()
                .ok_or(LOST)?
                .iter()
                .filter(|t| t["name"].as_str().is_some_and(supported));
            if op == "tools" {
                return Ok(json!({"tools":tools.map(|t| &t["name"]).collect::<Vec<_>>()}));
            }
            let mut tool = tools.find(|t| t["name"] == name).ok_or(BAD)?.clone();
            if let Some(props) = tool["inputSchema"]["properties"].as_object_mut() {
                props.remove("filename");
            }
            return Ok(tool);
        }
        let mut params = arguments(name, &args[1])?;
        self.verify()?;
        if matches!(name, "browser_file_upload" | "browser_drop") {
            files::stage(&self.provider, &mut params)?;
        }
        self.fields.clear();
        let reply = self.provider.call(name, params)?;
        let content = &reply["content"];
        if content.to_string().len() > 12000 {
            return Ok(
                json!({"ref":self.reference,"truncated":true,"next":"Use browser_find or a scoped browser_snapshot. Check the effect before retrying."}),
            );
        }
        Ok(json!({"ref":self.reference,"content":content}))
    }
}
