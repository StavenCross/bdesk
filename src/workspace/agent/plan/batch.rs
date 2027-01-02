//! One checkout, window binding and deadline span all Plans. Each starts with fresh selectors.
use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    plans: Vec<Value>,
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
            step::parse_rows(serde_json::from_value(rows).unwrap_or_default(), private).map_err(
                |mut error| {
                    error["failed_plan"] = json!(i + 1);
                    error["completed_plans"] = json!(0);
                    error["results"] = json!([]);
                    error
                },
            )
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
                Err((status, code)) => {
                    state.invalidate();
                    let mut failure = recovery(
                        i,
                        step,
                        stage,
                        (status, code),
                        self.web,
                        self.next_offset.as_deref(),
                    );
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
            next_offset: None,
            web: false,
            start: Instant::now(),
        };
        // A refreshed ticket must not authorize even a later Plan's input.
        let handoff = self.handoff_pending && plans.iter().flatten().any(Step::input);
        let mut results = Vec::new();
        for steps in &plans {
            self.invalidate();
            let result = if handoff {
                Err(recovery(
                    0,
                    &steps[0],
                    "before_plan",
                    ("refused", "handoff"),
                    steps[0].action == "web",
                    None,
                ))
            } else {
                run.one(self, steps)
            };
            match result {
                Ok(last) => results.push(last),
                Err(mut failure) => {
                    if batch {
                        failure["completed_plans"] = json!(results.len());
                        failure["failed_plan"] = json!(results.len() + 1);
                        return Ok(deliver(
                            failure,
                            results,
                            apps::authorized(seat, who, proof, &live),
                        ));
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
            return Ok(deliver(
                receipt,
                results,
                apps::authorized(seat, who, proof, &live),
            ));
        }
        Ok(receipt)
    }
}

// A late takeover must withhold observations without implying that no input ran.
fn deliver(mut receipt: Value, results: Vec<Value>, authority: Result<()>) -> Value {
    if let Err((_, code)) = authority {
        if receipt["status"] == "interrupted" {
            if let Some(data) = receipt.as_object_mut() {
                data.remove("map_info");
                data.remove("observation");
            }
            return receipt;
        }
        return json!({"status":"interrupted","reason":code,"stage":"delivery",
            "completed_plans":results.len(),"failed_step":null,"failed_plan":null,
            "retry_from":null,"next":"All Plans ran. Verify their effects before further input. Do not replay."});
    }
    receipt["results"] = Value::Array(results);
    receipt
}

#[test]
fn late_stop_preserves_progress_without_returning_contents() {
    let receipt = json!({"status":"completed","completed_plans":2,"map_info":"private","observation":"private"});
    let results = vec![json!({"text":"private"}), json!({"checked":true})];
    let value = crate::reply(Ok(deliver(receipt, results, Err(("refused", "handoff")))));
    assert_eq!(value["status"], "interrupted");
    assert_eq!(value["data"]["completed_plans"], 2);
    assert_eq!(value["data"]["stage"], "delivery");
    assert!(value["data"]["retry_from"].is_null());
    assert!(value["data"]["failed_step"].is_null());
    assert!(!value.to_string().contains("private"));
}

#[test]
fn lost_authority_keeps_partial_failure_but_withholds_observations() {
    let receipt = json!({"status":"interrupted","failed_plan":2,"completed_plans":1,
        "effect":"possible","map_info":"private","observation":"private"});
    let withheld = deliver(
        receipt,
        vec![json!({"text":"private"})],
        Err(("refused", "stopped")),
    );
    assert_eq!(withheld["effect"], "possible");
    assert_eq!(withheld["completed_plans"], 1);
    assert!(!withheld.to_string().contains("private"));
}
