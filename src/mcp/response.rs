use super::{Tool, Value, json};
impl Tool {
    pub(super) fn format_response(name: &str, mut answer: Value) -> Option<Value> {
        if name.ends_with("_screenshot") && answer["status"] == "verified" {
            let image = answer["data"].as_object_mut()?.remove("png")?;
            return Some(
                json!({"content":[{"type":"text","text":answer["data"].to_string()},{"type":"image","mimeType":"image/png","data":image}],"isError":false}),
            );
        }
        if name == "private_crop"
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
