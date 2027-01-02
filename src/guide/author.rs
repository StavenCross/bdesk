// Keep field guidance independent of submitted values, including unknown keys.
use super::*;

const SUBJECT: &str = "Use subject with type workflow and no id, or application, plugin or recipe with a nonempty id up to 256 bytes without control characters.";
const TITLE: &str =
    "Use title (not goal), a nonempty string up to 160 bytes without control characters.";
const INSTRUCTIONS: &str =
    "Supply instructions as nonempty text or an ordered list of nonempty strings.";
const VERIFY: &str = "Supply verify as nonempty text describing how to check the result.";
const PLAN: &str =
    "Use a valid nonempty plan of reusable steps without temporary references, or omit plan.";

pub(super) fn refusal(next: &str) -> Value {
    json!({"status":BAD.0,"code":BAD.1,"next":next})
}

// Normalize only incoming writes. Stored guides and existing readers use text.
pub(super) fn normalize(content: &mut Value) -> std::result::Result<(), &'static str> {
    let Some(obj) = content.as_object_mut() else {
        return Err("Supply a guide object with subject, title, instructions and verify.");
    };
    if !obj.get("title").is_some_and(Value::is_string) || obj.contains_key("goal") {
        return Err(TITLE);
    }
    if let Some(Value::Array(lines)) = obj.get_mut("instructions") {
        let steps = lines
            .iter()
            .map(|step| {
                step.as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(INSTRUCTIONS)
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let text = steps.join("\n");
        obj.insert("instructions".into(), Value::String(text));
    }
    Ok(())
}

pub(super) fn shape_error(content: &Value) -> &'static str {
    if serde_json::from_value::<Subject>(content["subject"].clone()).is_err() {
        SUBJECT
    } else if !content["instructions"].is_string() {
        INSTRUCTIONS
    } else if !content["verify"].is_string() {
        VERIFY
    } else if !content["plan"].is_null() && !content["plan"].is_array() {
        PLAN
    } else if !content["after"].is_null() && !content["after"].is_string() {
        "Use text for after or omit it."
    } else {
        "Use only subject, title, instructions, verify and optional plan and after in content. Updates also require an id outside content."
    }
}

impl Content {
    pub(super) fn problem(&self) -> Option<&'static str> {
        let subject = match self.subject.kind.as_str() {
            "workflow" => self.subject.id.is_none(),
            "application" | "plugin" | "recipe" => {
                self.subject.id.as_deref().is_some_and(|s| valid(s, 256))
            }
            _ => false,
        };
        if !subject {
            Some(SUBJECT)
        } else if !valid(&self.title, 160) {
            Some(TITLE)
        } else if self.instructions.trim().is_empty() {
            Some(INSTRUCTIONS)
        } else if self.verify.trim().is_empty() {
            Some(VERIFY)
        } else if self
            .plan
            .as_ref()
            .is_some_and(|steps| !crate::workspace::valid_guide_plan(&json!(steps).to_string()))
        {
            Some(PLAN)
        } else if json!(self).to_string().len() > LIMIT / 2 {
            Some("Reduce the encoded guide content to 32 KiB or less.")
        } else {
            None
        }
    }
}
