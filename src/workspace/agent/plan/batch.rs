//! One checkout, window binding and deadline span all Plans. Each starts with fresh selectors.
use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    plans: Vec<Vec<Value>>,
}

pub(super) fn parse_batch(body: &str, private: bool) -> std::result::Result<Vec<Vec<Step>>, Value> {
    let Ok(Batch { plans }) = serde_json::from_str(body) else {
        return Err(invalid_batch());
    };
    if !(1..=20).contains(&plans.len()) {
        return Err(invalid_batch());
    }
    plans
        .into_iter()
        .enumerate()
        .map(|(i, rows)| {
            step::parse_rows(rows, private).map_err(|mut error| {
                error["failed_plan"] = json!(i + 1);
                error["completed_plans"] = json!(0);
                error["results"] = json!([]);
                error
            })
        })
        .collect()
}

fn invalid_batch() -> Value {
    json!({"status":"interrupted","stage":"validation","completed":0,"completed_plans":0,
        "failed_plan":null,"failed_step":null,"reason":"invalid_batch","effect":"none",
        "results":[],"next":"Send plans as 1 to 20 arrays of 1 to 12 steps each."})
}

impl Run<'_> {
    fn one(
        &mut self,
        state: &mut DesktopState,
        steps: &[Step],
    ) -> std::result::Result<Value, Value> {
        self.web = steps[0].action == "web";
        self.context = None;
        let mut last = Value::Null;
        for (i, step) in steps.iter().enumerate() {
            let mut stage = "resolve";
            match self.execute(state, step, &last, &mut stage) {
                Ok(v) => last = v,
                Err((_, code)) => {
                    state.invalidate();
                    let mut failure = interrupted(i, step, stage, code);
                    failure["elapsed_ms"] = json!(self.start.elapsed().as_millis());
                    failure["remaining"] = json!(steps.len() - i - 1);
                    if failure::may_attach(code)
                        && let Some(c) = self.context.take()
                    {
                        c.attach(
                            state,
                            self.who,
                            self.seat,
                            &mut failure,
                            "interrupted",
                            || self.ready(),
                        );
                    }
                    return Err(failure);
                }
            }
        }
        Ok(last)
    }
}

impl DesktopState {
    pub(in crate::workspace::agent) fn plan(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        target: &str,
        body: &str,
        live: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.invalidate();
        let private = matches!(self.backend, Backend::Private(_));
        let batch = body.trim_start().starts_with('{');
        let parsed = if batch {
            parse_batch(body, private)
        } else {
            parse(body, private).map(|steps| vec![steps])
        };
        let plans = match parsed {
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
            context: None,
            checked_view: None,
            web: false,
            start: Instant::now(),
        };
        // A refreshed ticket must not authorize even a later Plan's input.
        let handoff = self.handoff_pending && plans.iter().flatten().any(Step::input);
        let mut results = Vec::new();
        for steps in &plans {
            self.invalidate();
            let result = if handoff {
                Err(interrupted(0, &steps[0], "before_plan", "handoff"))
            } else {
                run.one(self, steps)
            };
            match result {
                Ok(last) => results.push(last),
                Err(mut failure) => {
                    if batch {
                        failure["completed_plans"] = json!(results.len());
                        failure["failed_plan"] = json!(results.len() + 1);
                        if apps::authorized(seat, who, proof, &live).is_ok() {
                            failure["results"] = Value::Array(results);
                        }
                    }
                    return Ok(failure);
                }
            }
        }
        let steps = plans.last().unwrap();
        let mut receipt =
            json!({"status":"completed","elapsed_ms":run.start.elapsed().as_millis()});
        if batch {
            receipt["completed_plans"] = json!(results.len());
        } else {
            receipt["completed"] = json!(steps.len());
            receipt["last"] = results.pop().unwrap();
        }
        if let Some(c) = run.context.take() {
            c.attach(
                self,
                who,
                seat,
                &mut receipt,
                &steps.last().unwrap().action,
                || run.ready(),
            );
        }
        if let Some(view) = run.checked_view.take()
            && run.ready().is_ok()
        {
            receipt["observation"] = view;
        }
        if batch {
            apps::authorized(seat, who, proof, &live)?;
            receipt["results"] = Value::Array(results);
        }
        Ok(receipt)
    }
}
