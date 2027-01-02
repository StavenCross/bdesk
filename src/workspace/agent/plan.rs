//! A plan lives for one request. Only a fresh observation can supply a control.
use super::*;
use crate::workspace::seat::Seat;
use std::time::Instant;
mod batch;
mod failure;
mod step;
use failure::{hint, recovery};
use step::{Step, parse};
#[cfg(test)]
mod tests;

pub(crate) fn valid_guide_plan(body: &str, private: bool) -> bool {
    parse(body, private).is_ok()
}

fn unique(page: &Value, input: bool) -> Result<&str> {
    if page["truncated"] == true || page.get("next_offset").is_some() {
        return Err(("refused", "incomplete_scan"));
    }
    let rows = page["controls"]
        .as_array()
        .ok_or(("refused", "stale_control"))?;
    match rows.as_slice() {
        [] => Err(("refused", "control_not_found")),
        [row] => {
            if input
                && (row["enabled"] == false || row.get(3).is_some_and(|v| v["enabled"] == false))
            {
                return Err(("refused", "control_disabled"));
            }
            row.get("ref")
                .or_else(|| row.get(0))
                .and_then(Value::as_str)
                .ok_or(("refused", "stale_control"))
        }
        _ => Err(("refused", "ambiguous_control")),
    }
}

struct Run<'a> {
    who: &'a Session,
    seat: &'a Seat,
    proof: &'a str,
    target: &'a str,
    live: &'a dyn Fn() -> bool,
    binding: Option<apps::Binding>,
    context: Option<apps::Context>,
    checked_view: Option<Value>,
    next_offset: Option<String>,
    web: bool,
    start: Instant,
}
impl Run<'_> {
    fn ready(&self) -> Result<()> {
        if !(self.live)() {
            return Err(("refused", "caller_gone"));
        }
        if self.start.elapsed().as_secs() >= 18 {
            return Err(("refused", "plan_timeout"));
        }
        let mut state = self.seat.get()?;
        if state.refresh {
            return Err(("refused", "handoff"));
        }
        state
            .control
            .validate(self.who, self.proof, Instant::now())
            .map_err(|e| ("refused", e))
    }
    fn query(
        &mut self,
        desktop: &mut DesktopState,
        op: &str,
        role: Option<&str>,
        name: Option<&str>,
        compact: bool,
        search: Option<&str>,
    ) -> Result<Value> {
        self.ready()?;
        let query = json!([
            self.target,
            role.unwrap_or("*"),
            name,
            null,
            null,
            compact,
            search
        ])
        .to_string();
        desktop.scan = None;
        desktop.observation = None;
        let page = desktop.discover(
            self.who,
            op,
            &query,
            (self.web, self.binding),
            self.seat,
            || self.ready(),
        );
        if page.is_err() && desktop.scan.is_none() {
            return page;
        }
        let key = desktop
            .scan
            .as_ref()
            .and_then(apps::Scan::binding)
            .ok_or(("refused", "stale_control"))?;
        if *self.binding.get_or_insert(key) != key {
            return Err(("refused", "window_changed"));
        }
        self.ready()?;
        // Keep the continuation of the exact page used by this selector or check.
        self.next_offset = page
            .as_ref()
            .ok()
            .and_then(|v| continuation(op, v))
            .map(str::to_owned);
        self.context = desktop.context(self.who, None);
        page
    }
    fn execute(
        &mut self,
        desktop: &mut DesktopState,
        step: &Step,
        last: &Value,
        stage: &mut &'static str,
    ) -> Result<Value> {
        self.checked_view = None;
        let op = step.action.as_str();
        let role = step.role.as_deref();
        let name = step.name.as_deref();
        if step.query() {
            *stage = "query";
            return self.query(
                desktop,
                op,
                role,
                name,
                step.compact.unwrap_or(false),
                step.search.as_deref(),
            );
        }
        let page;
        let reference = if matches!(op, "shortcut" | "paste" | "keys") {
            self.query(desktop, "resolve", None, None, false, None)?;
            self.target
        } else if step.target.is_some() {
            unique(last, step.input())?
        } else {
            page = self.query(desktop, "resolve", role, name, false, None)?;
            unique(&page, step.input())?
        };
        self.ready()?;
        if !matches!(op, "shortcut" | "keys" | "paste") {
            self.context = desktop.context(self.who, Some(reference));
        }
        if let Some(name) = &step.value {
            let Some(apps::Scan::Controls { items, .. }) = desktop.scan.as_mut() else {
                return Err(("refused", "stale_control"));
            };
            let (_, control) = items
                .iter_mut()
                .find(|(r, _)| r == reference)
                .ok_or(("refused", "stale_control"))?;
            desktop
                .desktop
                .prepare_invocation(control, name)
                .map_err(|e| ("refused", e))?;
            self.ready()?;
        }
        *stage = "action";
        let result = if matches!(op, "keys" | "paste" | "shortcut") {
            desktop.scan = None;
            let text = step
                .keys
                .as_deref()
                .or(step.text.as_deref())
                .ok_or(("refused", "invalid_text"))?;
            let live = || (self.live)() && self.start.elapsed().as_secs() < 18;
            match self.binding {
                Some(apps::Binding::Private { window, .. }) => desktop.bound_shortcut(
                    self.who,
                    self.seat,
                    self.proof,
                    (reference, op, text),
                    Some(window),
                    &live,
                )?,
                Some(apps::Binding::Personal { .. }) => desktop.foreground_input(
                    self.who,
                    self.seat,
                    self.proof,
                    reference,
                    (op, text),
                    live,
                )?,
                None => return Err(("refused", "window_changed")),
            }
        } else {
            desktop.app(
                self.who,
                self.seat,
                self.proof,
                (
                    op,
                    reference,
                    step.value.as_deref().or(step.text.as_deref()).unwrap_or(""),
                ),
                || (self.live)() && self.start.elapsed().as_secs() < 18,
            )?
        };
        if let Some(check) = &step.check {
            *stage = "check";
            let matched = self.query(
                desktop,
                "present",
                check.role.as_deref(),
                check.name.as_deref(),
                false,
                None,
            )?;
            unique(&matched, false)?;
            if self.web {
                self.checked_view = Some(matched);
            }
            return Ok(json!({"checked":true}));
        }
        Ok(result)
    }
}

fn continuation<'a>(op: &str, page: &'a Value) -> Option<&'a str> {
    // Wait skips disabled rows. Its offset cannot page a controls or web query.
    if op == "wait" {
        return None;
    }
    page["next_offset"].as_str()
}

#[test]
fn usability_wait_offsets_cannot_page_through_disabled_rows() {
    let rows = (0..129).map(|n| n >= 64).collect::<Vec<_>>();
    let enabled = rows.iter().filter(|v| **v).count();
    assert_eq!(enabled, 65);
    assert_eq!(rows.iter().skip(64).take(64).filter(|v| **v).count(), 64);
    let page = json!({"truncated":true,"next_offset":"64"});
    for body in [
        r#"[{"action":"wait","name":"Apply"},{"action":"press","target":"previous"}]"#,
        r#"[{"action":"web"},{"action":"wait","name":"Apply"},{"action":"press","target":"previous"}]"#,
    ] {
        let steps = parse(body, false).ok().unwrap();
        let web = steps[0].action == "web";
        let i = steps.len() - 1;
        let offset = continuation(&steps[i - 1].action, &page);
        let failure = recovery(
            i,
            &steps[i],
            "resolve",
            ("refused", "incomplete_scan"),
            web,
            offset,
        );
        assert!(failure.get("next_offset").is_none());
        let advice = failure["next"].as_str().unwrap();
        assert!(advice.contains(if web { "app web" } else { "app controls" }));
        assert!(advice.contains("first page"));
    }
    assert_eq!(continuation("present", &page), Some("64"));
}
