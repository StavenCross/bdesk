use super::*;
pub(super) fn read_args() -> Result<Value> {
    use std::io::IsTerminal;
    let mut bytes = vec![];
    if !std::io::stdin().is_terminal() {
        std::io::stdin()
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| BAD)?;
    }
    if bytes.len() > LIMIT {
        return Err(BAD);
    }
    let args = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes).map_err(|_| BAD)?
    };
    Ok(args)
}
pub(super) fn accepts(arguments: &BTreeMap<String, String>, args: &Value) -> bool {
    args.as_object().is_some_and(|obj| {
        obj.keys().all(|k| arguments.contains_key(k))
            && arguments.iter().all(|(k, t)| {
                let Some(v) = obj.get(k) else {
                    return t.ends_with('?');
                };
                match t.strip_suffix('?').unwrap_or(t) {
                    "string" => v.is_string(),
                    "integer" => v.is_i64() || v.is_u64(),
                    "number" => v.is_number(),
                    "boolean" => v.is_boolean(),
                    "object" => v.is_object(),
                    "array" => v.is_array(),
                    _ => false,
                }
            })
    })
}

pub(super) fn valid_types(arguments: &BTreeMap<String, String>) -> bool {
    arguments.iter().all(|(k, t)| {
        id_ok(k)
            && matches!(
                t.strip_suffix('?').unwrap_or(t),
                "string" | "integer" | "number" | "boolean" | "object" | "array"
            )
    })
}
