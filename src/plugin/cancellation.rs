//! The CLI and MCP adapter run one foreground request at a time. Give that
//! request time to reap its children when the client terminates the host.
use super::*;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{PidfdFlags, getpgrp, getpid, pidfd_open, setpgid},
};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    flag,
};
use std::{
    os::fd::OwnedFd,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};
static IDLE: AtomicBool = AtomicBool::new(true);
static CANCEL: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<Option<()>> = OnceLock::new();
pub(super) struct Guard(Option<OwnedFd>);
impl Guard {
    pub(super) fn start(nested: bool) -> Result<Self> {
        let failed = ("unavailable", "recipe_monitor_unavailable");
        // A nested CLI supervises its own plugin group. Move just the supervisor
        // out of the recipe group and watch its leader through a stable pidfd.
        let parent = if nested {
            let leader = getpgrp();
            if leader == getpid() {
                return Err(("refused", "recipe_exec_unsupported"));
            }
            let fd = pidfd_open(leader, PidfdFlags::empty()).map_err(|_| failed)?;
            setpgid(None, None).map_err(|_| failed)?;
            Some(fd)
        } else {
            None
        };
        INSTALLED
            .get_or_init(|| {
                for sig in [SIGINT, SIGTERM, SIGHUP] {
                    flag::register_conditional_default(sig, &IDLE).ok()?;
                    flag::register(sig, &CANCEL).ok()?;
                }
                Some(())
            })
            .ok_or(failed)?;
        IDLE.store(false, SeqCst);
        Ok(Self(parent))
    }
    pub(super) fn live(&self) -> bool {
        !CANCEL.load(SeqCst)
            && self.0.as_ref().is_none_or(|fd| {
                matches!(
                    poll(
                        &mut [PollFd::new(fd, PollFlags::IN)],
                        Some(&Timespec::default())
                    ),
                    Ok(0)
                )
            })
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        IDLE.store(true, SeqCst);
        if CANCEL.load(SeqCst) {
            std::process::exit(1)
        }
    }
}
