//! Keep the two independent KDE choices across checkouts, never an open session.
use super::{Options, Props, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[derive(Clone, Copy)]
pub(super) enum Permission {
    Capture,
    Control,
}

impl Permission {
    fn tool(self, action: &str) -> Command {
        let purpose = match self {
            Self::Capture => "screencast",
            Self::Control => "remote-desktop",
        };
        let mut cmd = Command::new("/usr/bin/timeout");
        cmd.args(["-k", "1", "3", "/usr/bin/secret-tool", action]);
        if action == "store" {
            cmd.arg(format!("--label=Bdesk personal {purpose}"));
        }
        cmd.args(["application", "bdesk_v2", "portal", purpose])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }

    // A missing or unavailable wallet must still allow interactive consent.
    pub(super) fn request(self, opts: &mut Options<'_>) {
        opts.insert("persist_mode", Value::from(2u32));
        if let Ok(out) = self.tool("lookup").stdout(Stdio::piped()).output()
            && out.status.success()
            && let Ok(token) = String::from_utf8(out.stdout)
            && !token.trim().is_empty()
        {
            opts.insert("restore_token", Value::from(token.trim().to_owned()));
        }
    }

    // KDE may decline persistence. Only save replacements from validated grants.
    // Never put references on a command line or propagate tool diagnostics.
    pub(super) fn save(self, response: &mut Props) {
        let Some(token) = response
            .remove("restore_token")
            .and_then(|v| String::try_from(v).ok())
        else {
            return;
        };
        if !token.is_empty()
            && let Ok(mut child) = self.tool("store").stdin(Stdio::piped()).spawn()
        {
            if let Some(mut pipe) = child.stdin.take() {
                let _ = pipe.write_all(token.as_bytes());
            }
            let _ = child.wait();
        }
    }
}
