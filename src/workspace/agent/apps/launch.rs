//! Keep dispatch receipts separate from observations of an owned window.
use super::*;
impl DesktopState {
    pub(super) fn launch_app(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        arg: &str,
        electron: bool,
    ) -> Result<Value> {
        if let Backend::Personal { seat: display, .. } = &self.backend {
            use crate::workspace::backend::personal_command;
            let (mut cmd, receipt) = match catalog::resolve(arg, true)? {
                Launch::Direct(program) => (
                    personal_command(&program, false)?,
                    json!({"state":"started","next":"find"}),
                ),
                Launch::Desktop(path) if electron => {
                    // Launch only the same exported Flatpak ID. Never turn a
                    // desktop file command line into executable shell input.
                    let file = std::fs::read_to_string(path).map_err(|_| GONE)?;
                    if !file
                        .lines()
                        .any(|line| line.strip_prefix("X-Flatpak=") == Some(arg))
                    {
                        return Err(("refused", "electron_launcher_unsupported"));
                    }
                    let mut cmd = personal_command("/usr/bin/flatpak", false)?;
                    let list = std::process::Command::new("/usr/bin/flatpak")
                        .args(["list", "--app", "--columns=ref"])
                        .output()
                        .map_err(|_| GONE)?;
                    if !list.status.success() {
                        return Err(GONE);
                    }
                    let refs = std::str::from_utf8(&list.stdout).map_err(|_| GONE)?;
                    cmd.args([
                        "run",
                        "--env=ACCESSIBILITY_ENABLED=1",
                        unique_ref(arg, refs)?,
                    ]);
                    (
                        cmd,
                        json!({"state":"dispatched","observation_required":true,"next":"find"}),
                    )
                }
                Launch::Desktop(path) => {
                    let mut cmd = personal_command("/usr/bin/gio", false)?;
                    cmd.arg("launch").arg(path);
                    (
                        cmd,
                        json!({"state":"dispatched","observation_required":true,"next":"find"}),
                    )
                }
            };
            if electron {
                super::super::electron(&mut cmd);
            }
            display.monitor().map_err(|e| ("refused", e))?;
            let _flight = seat.begin(who, proof, "launch")?;
            let child = cmd
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|_| ("unavailable", "application_launch"))?;
            self.backend.editors().push(child);
            return Ok(receipt);
        }
        let Launch::Direct(program) = catalog::resolve(arg, false)? else {
            return Err(GONE);
        };
        let Backend::Private(ws) = &self.backend else {
            return Err(GONE);
        };
        let mut cmd = ws.command(&program);
        if electron {
            super::super::electron(&mut cmd);
        }
        let id = nonce().map_err(|e| ("unavailable", e))?;
        let _flight = seat.begin(who, proof, "launch")?;
        let child = cmd
            .spawn()
            .map_err(|_| ("unavailable", "application_launch"))?;
        let pid = child.id();
        self.backend.editors().push(child);
        self.apps.push(App {
            owner: who.clone(),
            id: id.clone(),
            name: arg.to_owned(),
            pid,
        });
        Ok(json!({"app":id,"state":"started","next":if electron {"web"} else {"controls"}}))
    }
}

fn unique_ref<'a>(id: &str, refs: &'a str) -> Result<&'a str> {
    let mut matches = refs
        .lines()
        .filter(|line| line.split_once('/').is_some_and(|(name, _)| name == id));
    let first = matches.next().ok_or(GONE)?;
    if matches.next().is_some() {
        return Err(("refused", "ambiguous_flatpak"));
    }
    Ok(first)
}

#[test]
fn flatpak_must_have_one_installed_ref() {
    let rows = "org.example.App/x86_64/stable\norg.example.AppBeta/x86_64/beta";
    assert_eq!(
        unique_ref("org.example.App", rows).unwrap(),
        "org.example.App/x86_64/stable"
    );
    assert!(
        unique_ref(
            "org.example.App",
            &format!("{rows}\norg.example.App/x86_64/beta")
        )
        .is_err()
    );
    assert!(unique_ref("org.example.Other", rows).is_err());
}
