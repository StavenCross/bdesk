//! Profile-specific pairing. Never substitute the other desktop's entry.
use super::*;
fn attributes(private: bool) -> [(&'static str, &'static str); 4] {
    [
        ("application", "bdesk_v2"),
        ("provider", "playwright-extension"),
        (
            "profile",
            if private {
                "chrome-native-private"
            } else {
                "chrome-default"
            },
        ),
        ("extension", include_str!("../../extension/id").trim()),
    ]
}

// Ask only for matching item counts on an already running login service.
// No item identifiers, contents or provider diagnostics leave this function.
fn counts(private: bool) -> Option<(usize, usize)> {
    use zbus::{
        blocking::{Proxy, connection::Builder},
        proxy::MethodFlags,
        zvariant::OwnedObjectPath,
    };
    let bus = Builder::session()
        .ok()?
        .method_timeout(Duration::from_secs(1))
        .build()
        .ok()?;
    let proxy = Proxy::new(
        &bus,
        "org.freedesktop.secrets",
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service",
    )
    .ok()?;
    let query = std::collections::HashMap::from(attributes(private));
    let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = proxy
        .call_with_flags("SearchItems", MethodFlags::NoAutoStart.into(), &(query,))
        .ok()??;
    Some((open.len(), locked.len()))
}

// Health and background connection use the same profile decision. An
// ambiguous entry must never be chosen implicitly by the lookup utility.
fn eligible(counts: Option<(usize, usize)>) -> Result<()> {
    match counts {
        None => Err(UNPAIRED),
        Some((0, 0)) => Err(("unavailable", "pairing_missing")),
        Some((0, 1)) => Err(("unavailable", "keyring_locked")),
        Some((1, 0)) => Ok(()),
        _ => Err(("unavailable", "pairing_ambiguous")),
    }
}
fn describe(private: bool, counts: Option<(usize, usize)>) -> Value {
    let (state, next) = match eligible(counts) {
        Err(UNPAIRED) => ("unavailable", "Check the login and Secret Service."),
        Err((_, "pairing_missing")) => ("missing", crate::guidance::missing_pairing(private)),
        Err((_, "keyring_locked")) => ("locked", "Unlock the login keyring, then refresh."),
        Ok(()) => ("stored", "Test with a disposable Example Domain tab."),
        _ => ("ambiguous", "Resolve duplicate entries for this profile."),
    };
    let mut entry = json!({"state":state,"next":next});
    if state == "stored" {
        entry["check"] = if private {
            json!({"cli":"bdesk private browser check","mcp":"private_browser_check",
                   "requires":"Private checkout, running private Chrome and no active browser task."})
        } else {
            json!({"cli":"bdesk browser check","mcp":"browser_check"})
        };
        let name = if private {
            "private_browser"
        } else {
            "personal_browser"
        };
        entry["check"]["compact"] = json!({"name":name,"arguments":{"action":"check"}});
    }
    entry
}

pub(crate) fn enrollment(private: bool) -> Value {
    describe(private, counts(private))
}

#[test]
fn only_one_unlocked_profile_entry_is_eligible() {
    assert_eq!(eligible(None), Err(UNPAIRED));
    for (counts, reason) in [
        ((0, 0), "pairing_missing"),
        ((0, 1), "keyring_locked"),
        ((1, 1), "pairing_ambiguous"),
        ((2, 0), "pairing_ambiguous"),
        ((0, 2), "pairing_ambiguous"),
    ] {
        assert_eq!(eligible(Some(counts)), Err(("unavailable", reason)));
    }
    assert_eq!(eligible(Some((1, 0))), Ok(()));
}

#[test]
fn missing_ambiguous_and_disconnected_are_distinct() {
    assert_eq!(
        describe(true, Some((1, 0)))["check"]["mcp"],
        "private_browser_check"
    );
    assert_eq!(describe(false, None)["state"], "unavailable");
    assert_eq!(describe(false, Some((0, 0)))["state"], "missing");
    assert_eq!(describe(false, Some((1, 1)))["state"], "ambiguous");
}

pub(super) fn pairing(private: bool) -> Result<Vec<u8>> {
    const TIMEOUT: &str = "/usr/bin/timeout";
    const LOOKUP: &str = "/usr/bin/secret-tool";
    for program in [TIMEOUT, LOOKUP] {
        crate::require_executable(program, "keyring_tool_unavailable")?;
    }
    eligible(counts(private))?;
    let output = Command::new(TIMEOUT)
        .args(["8", LOOKUP, "lookup"])
        .args(attributes(private).into_iter().flat_map(|(k, v)| [k, v]))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| UNPAIRED)?;
    let mut bytes = output.stdout;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if !output.status.success() || bytes.is_empty() || bytes.iter().any(u8::is_ascii_whitespace) {
        return Err(UNPAIRED);
    }
    Ok(bytes)
}
pub(super) fn personal_command(picker: bool) -> Result<(Command, Guard)> {
    let home = PathBuf::from(env::var_os("HOME").ok_or(MISSING)?);
    let root = home.join(".config/google-chrome");
    let pid = if picker {
        super::cold::running(&root)?.ok_or(MISSING)?
    } else {
        super::cold::ready(&root)?
    };
    let mut cmd = Command::new(bdesk::package::node());
    cmd.env_clear();
    for key in [
        "HOME",
        "PATH",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "LANG",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    Ok((Client::provider(cmd)?, browser_lifetime(root, pid)))
}

// Even a read can make the provider open another browser after a quit.
pub(super) fn browser_lifetime(root: PathBuf, pid: u32) -> Guard {
    Box::new(move || {
        if super::cold::running(&root) == Ok(Some(pid)) {
            Ok(())
        } else {
            Err(("refused", "browser_target_changed"))
        }
    })
}

#[test]
fn pairing_unavailable_on_disconnected_bus() {
    // Keep the real lookup off every live keyring, independent of wallet timing.
    if env::var("BDESK_DISCONNECTED_FIXTURE").as_deref() == Ok("1") {
        assert_eq!(
            env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(),
            "unix:path=/nonexistent/bdesk-test"
        );
        for private in [false, true] {
            assert_eq!(pairing(private).err(), Some(UNPAIRED));
        }
        return;
    }
    let out = Command::new(env::current_exe().unwrap())
        .env_clear()
        .env("BDESK_DISCONNECTED_FIXTURE", "1")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/bdesk-test",
        )
        .args([
            "--exact",
            "browser::profile::pairing_unavailable_on_disconnected_bus",
        ])
        .output()
        .unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"));
}

#[test]
#[ignore = "run in a unit with one masked dependency and a disconnected keyring"]
fn missing_browser_host_dependency() {
    assert_eq!(
        env::var("DBUS_SESSION_BUS_ADDRESS").as_deref(),
        Ok("unix:path=/nonexistent/bdesk-test")
    );
    let expected = match env::var("BDESK_MASKED").unwrap().as_str() {
        "node" => "node_unavailable",
        "secret-tool" | "timeout" => "keyring_tool_unavailable",
        _ => panic!("unknown fixture"),
    };
    let result = Client::start(false, Command::new(bdesk::package::node()), None);
    assert_eq!(result.err(), Some(("unavailable", expected)));
}

// The system utility owns the hidden prompt. Bdesk never accepts pairing
// material over stdio RPC, process arguments or an agent's input pipe.
pub(crate) fn enroll(private: bool) -> Result<Value> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err(("refused", "enrollment_terminal_required"));
    }
    let tool = "/usr/bin/secret-tool";
    crate::require_executable(tool, "keyring_tool_unavailable")?;
    match eligible(counts(private)) {
        Ok(()) | Err((_, "pairing_missing")) => {}
        Err(e) => return Err(e),
    }
    let profile = if private { "private" } else { "personal" };
    eprintln!(
        "Save or replace the {profile} Chrome pairing. Enter only this profile's Bdesk for Playwright value at the hidden prompt. Ctrl+C cancels."
    );
    let status = Command::new(tool)
        .arg("store")
        .arg(format!("--label=Bdesk {profile} Bdesk for Playwright"))
        .args(attributes(private).into_iter().flat_map(|(k, v)| [k, v]))
        .stdout(Stdio::null())
        .status()
        .map_err(|_| UNPAIRED)?;
    let entry = enrollment(private);
    if !status.success() || entry["state"] != "stored" {
        return Err(("unknown", "enrollment_unconfirmed"));
    }
    Ok(json!({"profile":profile,"pairing":"unchecked","check":entry["check"]}))
}
