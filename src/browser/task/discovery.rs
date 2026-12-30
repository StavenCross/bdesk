//! A discovery connection ends without claiming a tab. Selection starts a normal task.
use super::*;

pub(super) fn configure(cmd: &mut Command, op: &str, args: &[String]) -> Result<()> {
    cmd.env_remove("BDESK_CHROME_REQUEST");
    if matches!(op, "windows" | "select" | "reload_extension") {
        validate(op, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
        let request = if op == "reload_extension" {
            "list:reload".to_owned()
        } else if op == "windows" {
            format!("list:{}", args.first().map_or("0", String::as_str))
        } else {
            args[0].clone()
        };
        cmd.env("BDESK_CHROME_REQUEST", request);
    }
    Ok(())
}

pub(super) fn personal(op: &str, args: &[String]) -> Result<Client> {
    if op == "open" {
        return Client::connect(false);
    }
    let (mut command, lifetime) = super::super::profile::personal_command(true)?;
    configure(&mut command, op, args)?;
    Client::personal(false, (command, lifetime), false)
}

pub(super) fn request(mut client: Client, op: &str) -> Result<Value> {
    // Trigger the lazy provider. The fork sends one bounded discovery notification
    // instead of opening a page or establishing an automation session.
    if let Some(check) = &client.guard {
        check()?;
    }
    client.sequence += 1;
    client.send(json!({"jsonrpc":"2.0","id":client.sequence,"method":"tools/call","params":{"name":"browser_tabs","arguments":{"action":"list"}}}))?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let message = client
            .replies
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| LOST)?;
        if message["method"] == "notifications/bdesk/windows" {
            client.check_after_dispatch()?;
            let data = &message["params"];
            if op == "reload_extension" {
                return match data["reload"].as_str() {
                    Some("busy") => Err(("refused", "browser_busy")),
                    Some("requested") => Ok(
                        json!({"reload":"requested","next":"Run windows on the same profile and check extension_build. Use fresh targets."}),
                    ),
                    _ => Err(("unavailable", "extension_reload_unsupported")),
                };
            }
            let rows = data["tabs"].as_array().ok_or(LOST)?;
            if rows.len() > 12
                || data.to_string().len() > 14000
                || !rows
                    .iter()
                    .all(|row| row["target"].as_str().is_some_and(commands::valid_target))
            {
                return Err(LOST);
            }
            return Ok(data.clone());
        }
        if message.get("id").is_some() {
            return Err(("unavailable", "browser_discovery_unavailable"));
        }
    }
}
