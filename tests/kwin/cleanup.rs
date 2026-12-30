//! Stop only children spawned by the disposable guest.
use super::*;
pub(super) fn stop<const N: usize>(children: [(&str, Child); N]) {
    for (name, mut c) in children {
        if matches!(c.try_wait(), Ok(None)) {
            use rustix::process::{Pid, Signal, kill_process};
            let _ = kill_process(Pid::from_child(&c), Signal::TERM);
            let start = Instant::now();
            while matches!(c.try_wait(), Ok(None)) && start.elapsed() < Duration::from_secs(1) {
                thread::sleep(Duration::from_millis(25));
            }
            if matches!(c.try_wait(), Ok(None)) {
                eprintln!("guest {name} pending after termination");
            }
        }
    }
}
