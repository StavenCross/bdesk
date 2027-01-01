//! Optional context shares the selected task and the normal observation guard.
use super::*;

impl Task {
    // A failed optional read cannot turn an acknowledged navigation into a retry.
    // Retire a lost provider so a late reply cannot satisfy a future request.
    pub(super) fn attach_summary(
        &mut self,
        op: &str,
        args: &[String],
        data: &mut Value,
        start: Instant,
    ) -> bool {
        let change = matches!(op, "open" | "navigate" | "new_tab" | "fill")
            || op == "call"
                && args.get(1).is_some_and(|name| {
                    !native::reading(name)
                        && !matches!(
                            name.as_str(),
                            "browser_evaluate" | "browser_take_screenshot" | "browser_pdf_save"
                        )
                });
        if !change || data.get("next").is_some() || page::section(data, "Snapshot").is_some() {
            return false;
        }
        let now = Instant::now();
        let until = (now + Duration::from_secs(2)).min(start + Duration::from_secs(40));
        if now >= until {
            return false;
        }
        self.provider.read_deadline = Some(until);
        let summary = self.observe("observe", &[]);
        self.provider.read_deadline = None;
        match summary {
            Ok(view) => data["observation"] = view,
            Err(("unknown", _) | (_, "browser_target_changed" | "browser_tab_crashed")) => {
                data["next"] = json!(
                    "Connection ended. Check the current tab before continuing. Do not repeat the action."
                );
                return true;
            }
            Err(_) => {}
        }
        false
    }
}
