//! A plan lives for one request. Only a fresh observation can supply a control.
use super::*;
use crate::workspace::seat::Seat;
use std::time::Instant;
mod failure;
mod step;
use failure::{hint, interrupted};
use step::{Step, parse};
#[cfg(test)]
mod tests;

pub(crate) fn valid_guide_plan(body: &str) -> bool {
    parse(body, true).is_ok()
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
        let page = desktop.discover(self.who, op, &query, self.web, self.seat, || self.ready())?;
        let key = desktop
            .scan
            .as_ref()
            .and_then(apps::Scan::binding)
            .ok_or(("refused", "stale_control"))?;
        if *self.binding.get_or_insert(key) != key {
            return Err(("refused", "window_changed"));
        }
        self.ready()?;
        Ok(page)
    }
    fn execute(
        &mut self,
        desktop: &mut DesktopState,
        step: &Step,
        last: &Value,
        stage: &mut &'static str,
    ) -> Result<Value> {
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
            self.query(desktop, "controls", None, None, false, None)?;
            self.target
        } else if step.target.is_some() {
            unique(last, step.input())?
        } else {
            page = self.query(desktop, "controls", role, name, false, None)?;
            unique(&page, step.input())?
        };
        self.ready()?;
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
                (op, reference, step.text.as_deref().unwrap_or("")),
                self.live,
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
            return Ok(json!({"checked":true}));
        }
        Ok(result)
    }
}
impl DesktopState {
    pub(super) fn plan(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        target: &str,
        body: &str,
        live: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.invalidate();
        let steps = match parse(body, matches!(self.backend, Backend::Private(_))) {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };
        let mut run = Run {
            who,
            seat,
            proof,
            target,
            live,
            binding: None,
            web: steps[0].action == "web",
            start: Instant::now(),
        };
        // A refreshed ticket can arrive before the agent has seen the handback.
        if self.handoff_pending && steps.iter().any(Step::input) {
            return Ok(interrupted(0, &steps[0], "before_plan", "handoff"));
        }
        let mut last = Value::Null;
        for (i, step) in steps.iter().enumerate() {
            let mut stage = "resolve";
            match run.execute(self, step, &last, &mut stage) {
                Ok(v) => last = v,
                Err((_, code)) => {
                    self.invalidate();
                    let mut failure = interrupted(i, step, stage, code);
                    failure["elapsed_ms"] = json!(run.start.elapsed().as_millis());
                    failure["remaining"] = json!(steps.len() - i - 1);
                    return Ok(failure);
                }
            }
        }
        Ok(
            json!({"status":"completed","completed":steps.len(),"elapsed_ms":run.start.elapsed().as_millis(),"last":last}),
        )
    }
}
