//! Native item operations never fall back to activation or pointer events.
use super::*;
use serde_json::{Value, json};

const SELECTION: &str = "org.a11y.atspi.Selection";
const ACTION: &str = "org.a11y.atspi.Action";
const VALUE: &str = "org.a11y.atspi.Value";
const MISSING: &str = "selection_unavailable";
const CHANGED: &str = "control_changed";

fn option_probe(details: &mut Value, actions: &mut Vec<&'static str>, available: bool) {
    details["options_probe"] = json!({"available":available,"child_limit":options::OPTION_LIMIT});
    if available {
        actions.push("options");
    }
}

type Actions = Vec<(String, String, String)>;

pub(super) fn expansion(actions: &Actions, expand: bool) -> Result<i32> {
    let mut matches = actions.iter().enumerate().filter(|(_, a)| {
        a.0.eq_ignore_ascii_case(if expand { "expand" } else { "collapse" })
            || a.0.eq_ignore_ascii_case("expand or contract")
            || a.0.eq_ignore_ascii_case("expand or collapse")
    });
    let (i, _) = matches.next().ok_or("expansion_unavailable")?;
    if matches.next().is_some() {
        return Err("ambiguous_action");
    }
    Ok(i as i32)
}

pub(super) fn requested(input: &str, low: f64, high: f64) -> Result<f64> {
    input
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (low..=high).contains(v))
        .ok_or("invalid_value")
}

impl Desktop {
    pub(super) fn actions(&self, c: &Control) -> Result<Actions> {
        self.action_list(&self.interface(&c.object, ACTION)?)
    }
    fn numbers(&self, c: &Control) -> Result<[f64; 3]> {
        let p = self.interface(&c.object, "org.freedesktop.DBus.Properties")?;
        let field = |key: &str| -> Result<f64> {
            let v: zbus::zvariant::OwnedValue = p
                .call("Get", &(VALUE, key))
                .map_err(|_| "value_unavailable")?;
            f64::try_from(v)
                .ok()
                .filter(|n| n.is_finite())
                .ok_or("value_unavailable")
        };
        Ok([
            field("MinimumValue")?,
            field("MaximumValue")?,
            field("CurrentValue")?,
        ])
    }

    // A selection method accepts a child index. Recheck the indexed object
    // to prevent a model reorder from selecting a different, identically named item.
    fn child_index(&self, c: &Control) -> Result<i32> {
        let parent = c.parent.as_ref().ok_or(MISSING)?;
        let index: i32 = self
            .interface(&c.object, API)?
            .call("GetIndexInParent", &())
            .map_err(|_| MISSING)?;
        if index < 0 {
            return Err(CHANGED);
        }
        let proxy = self.interface(parent, API)?;
        let interfaces: Vec<String> = proxy.call("GetInterfaces", &()).map_err(|_| MISSING)?;
        if !interfaces.iter().any(|i| i == SELECTION) {
            return Err(MISSING);
        }
        let child: Object = proxy
            .call("GetChildAtIndex", &(index,))
            .map_err(|_| CHANGED)?;
        if child != c.object {
            return Err(CHANGED);
        }
        Ok(index)
    }

    pub fn details(&self, c: &Control, actions: &mut Vec<&'static str>) -> Value {
        let advertised = self.actions(c).unwrap_or_default();
        self.control_details(c, actions, &advertised)
    }

    pub(super) fn control_details(
        &self,
        c: &Control,
        actions: &mut Vec<&'static str>,
        advertised: &Actions,
    ) -> Value {
        let mut details = json!({});
        if c.enabled && c.role == "combo box" {
            option_probe(&mut details, actions, self.option_container(c).is_ok());
        }
        if c.enabled
            && c.item()
            && let Ok(i) = self.child_index(c)
        {
            actions.push("choose");
            details["index"] = json!(i);
            if c.role == "table cell"
                && let Some(parent) = &c.parent
                && let Ok(table) = self.interface(parent, "org.a11y.atspi.Table")
            {
                for (key, op) in [("row", "GetRowAtIndex"), ("column", "GetColumnAtIndex")] {
                    if let Ok(v) = table.call::<_, _, i32>(op, &(i,))
                        && v >= 0
                    {
                        details[key] = json!(v);
                    }
                }
            }
        }
        if c.enabled
            && let Some(open) = c.expanded
            && expansion(advertised, !open).is_ok()
        {
            actions.push(if open { "collapse" } else { "expand" });
        }
        if c.numeric()
            && let Ok([min, max, current]) = self.numbers(c)
        {
            details["value"] = json!({"min":min,"max":max,"current":current});
            if c.enabled {
                actions.push("set-value");
            }
        }
        details
    }

    pub fn change_control(
        &self,
        pid: u32,
        c: &Control,
        op: &str,
        input: &str,
        check: impl Fn() -> Result<()>,
        lease: impl Fn() -> Result<()>,
    ) -> Result<Value> {
        if op == "choose" && c.role == "option" {
            self.choose_option(pid, c, check, lease)?;
            return Ok(json!({"status":"dispatched","observation_required":true}));
        }
        let before = || {
            self.confirmed(pid, c)?;
            check()
        };
        before()?;
        match op {
            "set-value" if c.numeric() => {
                let [lo, hi, _] = self.numbers(c)?;
                let value = requested(input, lo, hi)?;
                let p = self.interface(&c.object, "org.freedesktop.DBus.Properties")?;
                before()?;
                p.call::<_, _, ()>(
                    "Set",
                    &(VALUE, "CurrentValue", zbus::zvariant::Value::from(value)),
                )
                .map_err(|_| "unknown")?;
                before().map_err(|_| "unknown")?;
                let [_, _, actual] = self.numbers(c).map_err(|_| "unknown")?;
                Ok(json!({"status":"observed","value":actual,"adjusted":actual!=value}))
            }
            "choose" if c.item() => {
                let parent = c.parent.as_ref().ok_or(MISSING)?;
                let selector = self.interface(parent, SELECTION)?;
                let index = selection_index(before, || self.child_index(c), lease)?;
                let accepted: bool = selector
                    .call("SelectChild", &(index,))
                    .map_err(|_| "unknown")?;
                if !accepted {
                    return Err("declined");
                }
                Ok(json!({"status":"dispatched","observation_required":true}))
            }
            "expand" | "collapse" if c.expanded.is_some() => {
                let expand = op == "expand";
                if c.expanded == Some(expand) {
                    return Ok(json!({"expanded":expand}));
                }
                let index = expansion(&self.actions(c)?, expand)?;
                let a = self.interface(&c.object, ACTION)?;
                before()?;
                let accepted: bool = a.call("DoAction", &(index,)).map_err(|_| "unknown")?;
                if !accepted {
                    return Err("declined");
                }
                Ok(json!({"status":"dispatched","observation_required":true}))
            }
            _ => Err("unsupported_control"),
        }
    }
}

// Resolve indices after slow window checks. Only the local checkout check
// may intervene between verifying the child and dispatching selection.
pub(super) fn selection_index(
    confirm: impl FnOnce() -> Result<()>,
    resolve: impl FnOnce() -> Result<i32>,
    lease: impl FnOnce() -> Result<()>,
) -> Result<i32> {
    confirm()?;
    let index = resolve()?;
    lease()?;
    Ok(index)
}

#[test]
fn selection_uses_position_after_window_check_and_honors_stop() {
    let position = std::cell::Cell::new(1);
    let result = selection_index(
        || {
            position.set(3);
            Ok(())
        },
        || Ok(position.get()),
        || Ok(()),
    );
    assert_eq!(result, Ok(3));
    assert_eq!(
        selection_index(|| Ok(()), || Ok(3), || Err("stopped")),
        Err("stopped")
    );
}

#[test]
fn usability_combo_only_lists_a_supported_probe() {
    for available in [false, true] {
        let mut details = json!({});
        let mut actions = vec!["focus"];
        option_probe(&mut details, &mut actions, available);
        assert_eq!(actions.contains(&"options"), available);
        assert_eq!(
            details["options_probe"],
            json!({"available":available,"child_limit":32})
        );
    }
}
