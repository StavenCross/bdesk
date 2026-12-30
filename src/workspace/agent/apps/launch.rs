//! Keep dispatch receipts separate from observations of an owned window.
use super::*;
impl DesktopState {
    pub(super) fn launch_app(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        arg: &str,
    ) -> Result<Value> {
        if let Backend::Personal { seat: display, .. } = &self.backend {
            use crate::workspace::backend::personal_command;
            let (mut cmd, receipt) = match catalog::resolve(arg, true)? {
                Launch::Direct(program) => (
                    personal_command(&program, false)?,
                    json!({"state":"started","next":"find"}),
                ),
                Launch::Desktop(path) => {
                    let mut cmd = personal_command("/usr/bin/gio", false)?;
                    cmd.arg("launch").arg(path);
                    (
                        cmd,
                        json!({"state":"dispatched","observation_required":true,"next":"find"}),
                    )
                }
            };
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
        Ok(json!({"app":id,"state":"started","next":"controls"}))
    }
}
