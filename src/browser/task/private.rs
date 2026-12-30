#[cfg(test)]
#[path = "handback_test.rs"]
mod tests;
// Use the existing serialized desktop service as the private task owner.
// A browser worker outside that service would outlive desktop authority.
use super::*;
use crate::workspace::service::{self, Target};

fn valid(op: &str, args: &[&str]) -> Result<()> {
    if op == "attach" {
        return Err(BAD);
    }
    if op == "check" && args.is_empty() {
        Ok(())
    } else {
        validate(op, args)
    }
}

pub(crate) fn invoke_private(op: &str, args: &[&str]) -> Result<Value> {
    valid(op, args)?;
    service::invoke(Target::Private, &["browser", op], json!(args).to_string())
}

#[derive(Default)]
pub(crate) struct Private {
    task: Option<Task>,
    suspended: bool,
}

impl Private {
    // The service resets the whole task on release, new checkout or Chrome
    // replacement. Only a viewer handback to the prior owner may use this path.
    pub(crate) fn suspend(&mut self) {
        if let Some(task) = &mut self.task {
            self.suspended = true;
            task.fields.clear();
        }
    }

    fn resume(&mut self, op: &str, args: &[String], guard: super::super::Guard) -> Result<Value> {
        if op != "observe" {
            return Err(("refused", "browser_observation_required"));
        }
        let task = self.task.as_mut().ok_or(STALE)?;
        if args.len() != 1 || args[0] != task.reference {
            return Err(STALE);
        }
        // Validate the renewed checkout at every provider call. Read the current page
        // even if the user navigated during handback.
        task.provider.guard = Some(guard);
        let reference = nonce().map_err(|_| OFF)?;
        let mut data = match task.observe(op, args) {
            Ok(data) => data,
            Err(error) => {
                *self = Self::default();
                return Err(error);
            }
        };
        task.reference = reference;
        data["ref"] = json!(task.reference);
        self.suspended = false;
        Ok(data)
    }
    pub(crate) fn run(
        &mut self,
        op: &str,
        body: &str,
        command: Command,
        root: PathBuf,
        guard: super::super::Guard,
    ) -> Result<Value> {
        let args: Vec<String> = serde_json::from_str(body).map_err(|_| BAD)?;
        if op == "attach" {
            return Err(BAD);
        }
        if self.suspended {
            return self.resume(op, &args, guard);
        }
        let connect = || {
            let mut command = command;
            discovery::configure(&mut command, op, &args)?;
            Client::start(false, command, Some((root, guard)))
        };
        if op == "check" {
            if !args.is_empty() {
                return Err(BAD);
            }
            if self.task.is_some() {
                return Err(("refused", "browser_busy"));
            }
            return probe(connect()?);
        }
        let (result, end) = execute(&mut self.task, op, &args, connect)?;
        if end {
            self.task = None;
        }
        result
    }
}
