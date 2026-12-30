use super::*;
pub(super) fn starts_connection(op: &str) -> bool {
    matches!(
        op,
        "open" | "attach" | "select" | "windows" | "reload_extension"
    )
}
pub fn cli(args: &[&str], invoke: fn(&str, &[&str]) -> Result<Value>) -> Result<Value> {
    match args {
        ["tools", r] => invoke("tools", &[r]),
        ["describe", r, name] => invoke("describe", &[r, name]),
        ["call", r, name] => {
            let mut body = String::new();
            io::stdin()
                .take(8193)
                .read_to_string(&mut body)
                .map_err(|_| BAD)?;
            invoke("call", &[r, name, &body])
        }
        ["reload-extension"] => invoke("reload_extension", &[]),
        ["windows"] => invoke("windows", &[]),
        ["windows", cursor] => invoke("windows", &[cursor]),
        ["select", target] => invoke("select", &[target]),
        ["attach", "--pick"] => invoke("attach", &[]),
        ["open" | "attach"] | ["navigate" | "new-tab", _] => {
            let mut url = String::new();
            io::stdin()
                .take(2050)
                .read_to_string(&mut url)
                .map_err(|_| BAD)?;
            let url = url.trim_end_matches('\n');
            if args.len() == 1 {
                invoke(args[0], &[url])
            } else {
                invoke(
                    if args[0] == "new-tab" {
                        "new_tab"
                    } else {
                        "navigate"
                    },
                    &[args[1], url],
                )
            }
        }
        ["fill", reference, field] => {
            let mut text = String::new();
            io::stdin()
                .take(2049)
                .read_to_string(&mut text)
                .map_err(|_| BAD)?;
            invoke("fill", &[reference, field, &text])
        }
        [op @ ("read" | "links" | "tabs"), reference, cursor] => invoke(op, &[reference, cursor]),
        [
            op @ ("observe" | "links" | "tabs" | "fields" | "close"),
            reference,
        ] => invoke(op, &[reference]),
        _ => Err(BAD),
    }
}
pub(super) fn validate(op: &str, args: &[&str]) -> Result<()> {
    match (op, args) {
        ("tools", [r]) | ("describe", [r, _]) if r.len() == 32 => {}
        ("call", [r, name, body]) if r.len() == 32 => {
            native::arguments(name, body)?;
        }
        ("windows" | "reload_extension", []) => {}
        ("windows", [cursor]) if cursor.parse::<u32>().is_ok() => {}
        ("select", [target]) if valid_target(target) => {}
        ("attach", []) => {}
        ("open" | "attach", [url]) => page::validate(url)?,
        ("navigate" | "new_tab", [reference, url]) if reference.len() == 32 => page::validate(url)?,
        ("fill", [reference, field, text])
            if reference.len() == 32 && field.len() == 32 && fields::valid(text) => {}
        ("read" | "links" | "tabs", [reference, cursor])
            if reference.len() == 32 && (1..=80).contains(&cursor.len()) => {}
        ("observe" | "links" | "tabs" | "fields" | "close", [reference])
            if reference.len() == 32 => {}
        _ => return Err(BAD),
    }
    Ok(())
}

#[test]
fn target_ids_are_explicit_and_scoped() {
    let target = "0123456789abcdef0123456789abcdef.15.27";
    assert!(validate("windows", &[]).is_ok());
    assert!(validate("select", &[target]).is_ok());
    for bad in [
        "",
        "15.27",
        "0123456789abcdef0123456789abcdef.15.27.extra",
        "windows",
        "0123456789abcdef0123456789abcdef.15.-1",
    ] {
        assert!(validate("select", &[bad]).is_err());
    }
}

pub(super) fn valid_target(target: &str) -> bool {
    let mut parts = target.split('.');
    parts
        .next()
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        && (0..2).all(|_| {
            parts
                .next()
                .is_some_and(|s| s.parse::<u32>().is_ok_and(|v| v.to_string() == s))
        })
        && parts.next().is_none()
}
pub(super) fn path() -> Result<PathBuf> {
    let session = Session::current().map_err(|c| ("refused", c))?;
    worker::socket(&session.binding[..32])
}

#[test]
fn page_calls_reject_unsupported_tools_and_non_objects_before_dispatch() {
    let reference = "a".repeat(32);
    for (name, body) in [
        ("browser_tabs", "{}"),
        ("browser_snapshot", r#"{"filename":"out"}"#),
        ("browser_click", "[]"),
    ] {
        assert!(validate("call", &[&reference, name, body]).is_err());
    }
}
