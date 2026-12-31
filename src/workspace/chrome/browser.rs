use super::super::seat::Seat;
use super::*;
use bdesk::checkout::Session;

#[test]
fn no_provider_dispatch_after_takeover_stop_or_new_checkout() {
    let seat = Seat::default();
    let who = Session::new("codex", "Fixture", "one").unwrap();
    let grant = || {
        seat.get()
            .unwrap()
            .control
            .checkout(&who, Instant::now())
            .unwrap()
    };
    let first = grant();
    let _flight = seat.begin(&who, &first, "browser").unwrap();
    assert!(authorized(&seat, &who, &first).is_ok());
    seat.get().unwrap().control.takeover();
    assert!(authorized(&seat, &who, &first).is_err());
    seat.get().unwrap().control.pause();
    let next = grant();
    assert!(authorized(&seat, &who, &first).is_err());
    seat.operator("stop").unwrap();
    assert!(authorized(&seat, &who, &next).is_err());
}

fn authorized(seat: &Seat, who: &Session, proof: &str) -> Result<()> {
    let mut state = seat.get()?;
    if state.stopped || state.display_lost || state.refresh || state.flight != Some("browser") {
        return Err(("refused", "private_browser_interrupted"));
    }
    state
        .control
        .validate(who, proof, Instant::now())
        .map_err(|e| ("refused", e))
}

impl Workspace {
    pub(super) fn browser_command(&self) -> Command {
        // Only Chrome needs the filtered login bus. Node uses the workspace bus.
        self.command(bdesk::package::node())
    }
    pub(in crate::workspace) fn browse(
        &mut self,
        task: &mut crate::browser::task::Private,
        who: &Session,
        seat: &Seat,
        proof: &str,
        op: &str,
        body: &str,
    ) -> Result<serde_json::Value> {
        let _flight = seat.begin(who, proof, "browser")?;
        let missing = ("unavailable", "private_chrome_required");
        let root = private_root(Path::new(&env::var_os("HOME").ok_or(UNSAFE)?))?;
        let previous = self.chrome;
        self.reconcile_chrome(&root);
        if previous != self.chrome {
            *task = Default::default();
        }
        let pid = self.chrome.ok_or(missing)?;
        if self.retired(pid) != Some(false) || !Self::chrome_process(&root, pid) {
            *task = Default::default();
            if !self.children.0.iter().any(|c| c.id() == pid) {
                self.chrome = None;
            }
            return Err(missing);
        }
        let command = self.browser_command();
        let (seat, who, proof, path) = (seat.clone(), who.clone(), proof.to_owned(), root.clone());
        let guard = Box::new(move || {
            if !Self::chrome_process(&path, pid) {
                return Err(missing);
            }
            authorized(&seat, &who, &proof)
        });
        task.run(op, body, command, root, guard)
    }
}
