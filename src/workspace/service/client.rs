use super::*;
fn control_query(id: &str, filters: &[&str]) -> Result<Value> {
    // Preserve legacy exact names even when the name resembles a new flag.
    let legacy = match filters {
        [role, name] | [role, name, "--offset", _]
            if !role.starts_with("--") && name.starts_with("--") && *name != "--compact" =>
        {
            Some(*name)
        }
        _ => None,
    };
    let mut role = "*";
    let (mut name, mut offset, mut path, mut search) = (None, None, None, None);
    let mut compact = false;
    let mut args = filters.iter().copied();
    let mut position = 0;
    while let Some(key) = args.next() {
        let i = position;
        if i == 1 && legacy.is_some() {
            name = legacy;
            position += 1;
            continue;
        }
        match key {
            "--compact" if !compact => compact = true,
            "--search" if search.is_none() => search = Some(args.next().ok_or(BAD)?),
            "--name" if name.is_none() => name = Some(args.next().ok_or(BAD)?),
            "--offset" if offset.is_none() => offset = Some(args.next().ok_or(BAD)?),
            "--path" if path.is_none() => path = Some(args.next().ok_or(BAD)?),
            k if k.starts_with("--") => return Err(BAD),
            k if i == 0 => {
                role = k;
                position += 1;
            }
            k if i == 1 && name.is_none() => {
                name = Some(k);
                position += 1;
            }
            _ => return Err(BAD),
        }
    }
    if role.is_empty()
        || role.len() > 32
        || [name, search]
            .into_iter()
            .flatten()
            .any(|s| s.is_empty() || s.chars().count() > 1024)
    {
        return Err(BAD);
    }
    Ok(json!([id, role, name, offset, path, compact, search]))
}

pub fn call(target: Target, args: &[&str]) -> Result<Value> {
    if let ["app", op @ ("plan" | "keys" | "paste"), id] = args {
        return call(target, &[op, id]);
    }
    if let ["pointer", reference, command] = args {
        return invoke(target, &["pointer", reference], command.to_string());
    }
    if let ["screenshot", scope] = args {
        return invoke(target, &["screenshot", scope], "file".into());
    }
    if let [
        "app",
        op @ ("read" | "set-value" | "invoke" | "inspect"),
        reference,
        range,
    ] = args
    {
        return invoke(target, &[op, reference], range.to_string());
    }
    if let ["app", "inspect", id, "--offset", offset] = args {
        return invoke(target, &["inspect", id], offset.to_string());
    }
    if let [
        "app",
        op @ ("controls" | "focused" | "wait" | "web" | "tree" | "web-tree"),
        id,
        filters @ ..,
    ] = args
        && !filters.is_empty()
    {
        let query = control_query(id, filters)?;
        return invoke(target, &["app", op], query.to_string());
    }
    if let [
        op @ ("point" | "crop" | "click" | "drag" | "app" | "select" | "shortcut"),
        reference,
        offset,
    ] = args
        && (target == Target::Private || matches!(*op, "app" | "select"))
    {
        return invoke(target, &[op, reference], offset.to_string());
    }
    if let [op @ ("click" | "drag" | "hover"), reference, offset] = args
        && target == Target::Personal
    {
        return invoke(target, &[op, reference], offset.to_string());
    }
    let mut body = String::new();
    if matches!(
        args,
        [
            "keys" | "paste" | "plan" | "type" | "insert" | "append" | "key",
            _
        ]
    ) {
        std::io::stdin()
            .take(65537)
            .read_to_string(&mut body)
            .map_err(|_| BAD)?;
        if body.len() > 65536 {
            return Err(BAD);
        }
    }
    invoke(target, args, body)
}
pub fn invoke(target: Target, args: &[&str], body: String) -> Result<Value> {
    if body.len() > 65536 {
        return Err(BAD);
    }
    let (op, arg) = match args {
        [op @ ("keys" | "paste"), id] if !body.is_empty() => (*op, *id),
        ["plan", id] => ("plan", *id),
        ["app", "type" | "append" | "insert" | "select" | "shortcut"] => return Err(BAD),
        [op @ ("new-x11" | "key" | "click" | "drag" | "hover"), arg]
            if target == Target::Personal =>
        {
            (*op, *arg)
        }
        [
            op @ ("app" | "read" | "set-value" | "invoke" | "inspect" | "select" | "insert"),
            arg,
        ] if !body.is_empty() => (*op, *arg),
        ["browser", op] if target == Target::Private && !body.is_empty() => ("browser", *op),
        [op @ ("point" | "crop" | "click" | "drag" | "shortcut"), arg]
            if target == Target::Private && !body.is_empty() =>
        {
            (*op, *arg)
        }
        [op @ ("focus" | "chrome")] if target == Target::Private => (*op, ""),
        ["pointer", reference] if !body.is_empty() => ("pointer", *reference),
        ["screenshot", scope] => ("screenshot", *scope),
        ["screen-check"] if target == Target::Personal => ("screen-check", ""),
        [
            op @ ("status" | "stop" | "play" | "handback" | "reopen" | "checkout" | "release"
            | "observe"),
        ] => (*op, ""),
        [op @ ("new" | "append" | "type" | "save" | "close"), arg] => (*op, *arg),
        _ => return Err(BAD),
    };
    request(target, op, arg, body)
}
pub(crate) fn plugin_context(target: Target) -> Result<Value> {
    request(target, "plugin-context", "", String::new())
}
fn request(target: Target, op: &str, arg: &str, body: String) -> Result<Value> {
    let dir = directory(target)?;
    let operator = matches!(op, "status" | "stop" | "play" | "handback");
    let session = if operator {
        None
    } else {
        Some(Session::current().map_err(|e| ("refused", e))?)
    };
    let ticket = session.as_ref().map(|s| dir.join(&s.binding));
    let proof = ticket
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    // A recipe must not acquire a replacement checkout after human handback.
    let generation = || {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(proof.as_bytes()))
    };
    if !operator && env::var("BDESK_GENERATION").is_ok_and(|stamp| stamp != generation()) {
        return Err(("refused", "stale_checkout"));
    }
    let stamp = (op == "plugin-context").then(generation);
    let path = if operator {
        dir.join("operator")
    } else {
        dir.join(endpoint("control"))
    };
    let mut socket = connect(target, op, &path)?;
    secure(&socket)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(if operator {
            2
        } else if op == "plan" {
            40
        } else if op == "browser" {
            100
        } else if matches!(
            op,
            "screen-check" | "screenshot" | "pointer" | "keys" | "paste"
        ) || (target == Target::Personal
            && op == "app"
            && matches!(
                arg,
                "hover" | "click" | "double-click" | "right-click" | "scroll-up" | "scroll-down"
            ))
        {
            58
        } else {
            25
        })))
        .map_err(|_| IO)?;
    let request = Request {
        #[cfg(feature = "diagnostics")]
        trace: (!operator).then(crate::diagnostics::trace),
        session,
        proof,
        op: if matches!(op, "handback" | "play") {
            endpoint(op)
        } else {
            op.into()
        },
        arg: arg.into(),
        body,
    };
    serde_json::to_writer(&mut socket, &request).map_err(|_| LOST)?;
    socket.write_all(b"\n").map_err(|_| LOST)?;
    let response = if op == "screenshot" {
        let mut line = Vec::new();
        BufReader::new(&socket)
            .take(128 * 1024 * 1024)
            .read_until(b'\n', &mut line)
            .map_err(|_| LOST)?;
        line
    } else if op == "plan" && request.body.trim_start().starts_with('{') {
        // Up to twenty ordinary results and one application context.
        line::limited(&socket, 21 * 1024 * 1024)?
    } else {
        read_line(&socket)?
    };
    let mut value: Value = serde_json::from_slice(&response).map_err(|_| LOST)?;
    if let Some(stamp) = stamp
        && value["status"] == "verified"
    {
        value["data"]["generation"] = json!(stamp);
    }
    if value["status"] == "verified" {
        crate::map::desktop(op, arg, &request.body, &mut value["data"]);
        crate::guide::desktop(op, arg, &request.body, &mut value["data"]);
    }
    Ok(value)
}

#[test]
fn usability_compact_and_literal_names() {
    let query = |args: &[&str]| control_query("app", args).unwrap();
    for suffix in [vec![], vec!["--offset", "64"]] {
        let mut before = vec!["--compact", "button"];
        let mut after = vec!["button", "--compact"];
        before.extend(&suffix);
        after.extend(&suffix);
        let q = query(&after);
        assert_eq!(query(&before), q);
        assert_eq!(q[5], true);
        assert!(q[2].is_null());
    }
    assert_eq!(query(&["button", "--name", "--compact"])[2], "--compact");
    assert_eq!(query(&["button", "--literal"])[2], "--literal");
    assert_eq!(
        query(&["button", "--name", &"語".repeat(101)])[2],
        "語".repeat(101)
    );
}
