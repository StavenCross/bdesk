//! Keep one consented portal connection for this checkout only.
use super::*;
use bdesk::portal::Remote;
impl Seat {
    pub fn remote(
        &self,
        who: &Session,
        proof: &str,
        connect: impl FnOnce() -> std::result::Result<Remote, &'static str>,
    ) -> Result<Arc<Remote>> {
        let validate = |s: &mut State| {
            s.control
                .validate(who, proof, Instant::now())
                .map_err(|e| ("refused", e))
        };
        {
            let mut s = self.get()?;
            validate(&mut s)?;
            if let Some(input) = &s.remote {
                return Ok(input.clone());
            }
        }
        let input = Arc::new(connect().map_err(|e| ("unavailable", e))?);
        let mut s = self.get()?;
        validate(&mut s)?;
        s.remote = Some(input.clone());
        Ok(input)
    }
}
// An in-flight gesture must close its own grant before handback can finish.
fn take_idle<T>(cached: &mut Option<Arc<T>>) -> Option<T> {
    cached.take().and_then(Arc::into_inner)
}
impl State {
    pub fn revoke_remote(&mut self) {
        self.clear_gesture();
        if let Some(remote) = take_idle(&mut self.remote) {
            // Never wait for the portal while holding the operator mutex.
            std::thread::spawn(move || drop(remote));
        }
    }
}

#[test]
fn play_is_not_a_human_handback() {
    let seat = Seat::default();
    seat.get().unwrap().control = Control::Human;
    assert!(seat.operator("play").is_err());
    assert_eq!(
        seat.operator("status").unwrap()["control"]["owner"],
        "human"
    );
    seat.operator("stop").unwrap();
    assert_eq!(seat.operator("play").unwrap()["control"]["owner"], "paused");
}

#[test]
fn revoke_during_input_leaves_last_drop_with_the_gesture() {
    let input = Arc::new(());
    let mut cached = Some(input.clone());
    assert!(take_idle(&mut cached).is_none());
    assert!(cached.is_none());
    assert_eq!(Arc::strong_count(&input), 1);
    assert!(take_idle(&mut Some(input)).is_some());
}
