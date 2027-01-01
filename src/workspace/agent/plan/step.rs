//! Validate the whole request before the first possible effect.
use super::*;
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    pub role: Option<String>,
    pub name: Option<String>,
}
impl Selector {
    fn valid(&self) -> bool {
        self.role
            .as_deref()
            .is_none_or(|r| !r.is_empty() && r != "*")
            && (self.role.is_some() || self.name.as_deref().is_some_and(|n| !n.is_empty()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    pub action: String,
    pub role: Option<String>,
    pub name: Option<String>,
    pub search: Option<String>,
    pub target: Option<String>,
    pub value: Option<String>,
    pub text: Option<String>,
    pub keys: Option<String>,
    pub compact: Option<bool>,
    pub check: Option<Selector>,
}

impl Step {
    pub fn query(&self) -> bool {
        matches!(self.action.as_str(), "controls" | "web" | "wait")
    }
    pub fn input(&self) -> bool {
        !self.query() && !matches!(self.action.as_str(), "inspect" | "read")
    }
    fn validate(&self, private: bool, previous: bool) -> std::result::Result<(), &'static str> {
        let op = self.action.as_str();
        match (&self.value, op) {
            (Some(v), "invoke")
                if !v.is_empty() && v.len() <= 256 && !v.chars().any(char::is_control) => {}
            (Some(_), _) | (None, "invoke") => return Err("invalid_action_value"),
            _ => (),
        }
        let filter = self.role.is_some() || self.name.is_some();
        let selector = Selector {
            role: self.role.clone(),
            name: self.name.clone(),
        };
        if !matches!(
            op,
            "controls"
                | "web"
                | "wait"
                | "type"
                | "insert"
                | "append"
                | "press"
                | "invoke"
                | "hover"
                | "click"
                | "double-click"
                | "right-click"
                | "scroll-up"
                | "scroll-down"
                | "focus"
                | "read"
                | "inspect"
                | "keys"
                | "paste"
                | "shortcut"
                | "expand"
                | "collapse"
                | "choose"
        ) {
            return Err("unsupported_action");
        }
        if self
            .check
            .as_ref()
            .is_some_and(|c| !self.input() || !c.valid())
        {
            return Err("invalid_check");
        }
        if self
            .search
            .as_ref()
            .is_some_and(|s| !self.query() || self.name.is_some() || s.trim().is_empty())
        {
            return Err("invalid_search");
        }
        if self.compact.is_some() && !self.query() {
            return Err("unexpected_compact");
        }
        if matches!(op, "keys" | "paste") {
            if filter
                || self.keys.is_some()
                || self.target.is_some()
                || apps::shortcut::batch(op, self.text.as_deref().unwrap_or("")).is_err()
            {
                return Err("invalid_foreground_text");
            }
            return Ok(());
        }
        if matches!(op, "type" | "insert" | "append") != self.text.is_some()
            || (matches!(op, "append" | "insert") && self.text.as_deref() == Some(""))
            || self.text.as_ref().is_some_and(|s| s.contains('\0'))
        {
            return Err("invalid_text");
        }
        if op == "shortcut" {
            if !private {
                return Err("private_only");
            }
            if filter
                || self.target.is_some()
                || apps::shortcut::symbols(self.keys.as_deref().unwrap_or("")).is_err()
            {
                return Err("invalid_shortcut");
            }
            return Ok(());
        }
        if self.keys.is_some() {
            return Err("unexpected_keys");
        }
        if self.target.is_some() {
            if self.target.as_deref() != Some("previous") || !previous || self.query() || filter {
                return Err("invalid_previous");
            }
        } else if (filter || (op == "wait" && self.search.is_none()) || !self.query())
            && !selector.valid()
        {
            return Err("invalid_selector");
        }
        Ok(())
    }
}

pub(super) fn parse(body: &str, private: bool) -> std::result::Result<Vec<Step>, Value> {
    let rows = serde_json::from_str(body).unwrap_or_default();
    parse_rows(rows, private)
}

pub(super) fn parse_rows(rows: Vec<Value>, private: bool) -> std::result::Result<Vec<Step>, Value> {
    let invalid = |index: Option<usize>, code: &str| {
        json!({"status":"interrupted","stage":"validation",
        "completed":0,"failed_step":index,"reason":code,"effect":"none","retry_from":1,"next":hint(code)})
    };
    if !(1..=12).contains(&rows.len()) {
        return Err(invalid(None, "invalid_plan"));
    }
    let mut previous = false;
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            let fail = |code| invalid(Some(i + 1), code);
            // Serde also accepts positional struct arrays. Require named actions.
            if !row.is_object() || row["check"].is_array() {
                return Err(fail("invalid_step"));
            }
            let step: Step = serde_json::from_value(row).map_err(|_| fail("invalid_step"))?;
            if i != 0 && step.action == "web" {
                return Err(fail("web_first"));
            }
            step.validate(private, previous).map_err(fail)?;
            previous = step.query();
            Ok(step)
        })
        .collect()
}
