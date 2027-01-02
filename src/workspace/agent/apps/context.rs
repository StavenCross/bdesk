use super::*;
pub(in crate::workspace::agent) fn authorized(
    seat: &Seat,
    who: &Session,
    proof: &str,
    live: &impl Fn() -> bool,
) -> Result<()> {
    if !live() {
        return Err(("refused", "caller_gone"));
    }
    let mut state = seat.get()?;
    if state.refresh {
        return Err(("refused", "handoff"));
    }
    state
        .control
        .validate(who, proof, Instant::now())
        .map_err(|e| ("refused", e))
}

// Keep only the identity from this request. Never retain a previous observation.
#[derive(Default)]
pub(in crate::workspace::agent) struct Context {
    id: Option<String>,
    target: String,
    binding: Option<Binding>,
    web: bool,
    heading: Option<String>,
}
use discovery::Selected;
impl DesktopState {
    pub(in crate::workspace::agent) fn context(
        &self,
        who: &Session,
        reference: Option<&str>,
    ) -> Option<Context> {
        let scan = self.scan.as_ref()?;
        let Scan::Controls {
            window,
            items,
            editor: false,
            ..
        } = scan
        else {
            return None;
        };
        let heading = if let Some(r) = reference {
            let (_, c) = items.iter().find(|(key, _)| key == r)?;
            matches!(c.role, "menu" | "menu item" | "toggle").then(|| c.name.clone())
        } else {
            None
        };
        let (target, web) = match window {
            Selected::Private(_, web, pid) => (
                self.apps
                    .iter()
                    .find(|a| a.owner == *who && a.pid == *pid)?
                    .id
                    .clone(),
                *web,
            ),
            Selected::Personal { id, web, .. } => (id.clone(), *web),
        };
        Some(Context {
            id: window.map_id(self, who),
            target,
            web,
            binding: scan.binding(),
            heading,
        })
    }

    pub(in crate::workspace::agent) fn app_reply(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        request: (&str, &str, &str),
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        let (op, arg, _) = request;
        let before = self.context(who, Some(arg));
        let mut result = self.app(who, seat, proof, request, &live)?;
        if matches!(
            op,
            "search"
                | "find"
                | "list"
                | "window"
                | "diagnose"
                | "diagnose-web"
                | "read"
                | "tree"
                | "web-tree"
                | "focused"
        ) {
            return Ok(result);
        }
        let context = before.or_else(|| self.context(who, None)).or_else(|| {
            let web = op == "launch-electron";
            if web || op == "launch" {
                return Some(Context {
                    target: result["app"].as_str().unwrap_or_default().into(),
                    id: (!web && result.get("code").is_none()).then(|| arg.to_owned()),
                    web,
                    ..Default::default()
                });
            }
            if !matches!(op, "focus" | "shortcut") {
                return None;
            }
            let id = self
                .apps
                .iter()
                .find(|a| a.owner == *who && a.id == arg)
                .map(|a| a.name.clone());
            Some(Context {
                id,
                target: arg.to_owned(),
                ..Default::default()
            })
        });
        if let Some(c) = context {
            c.attach(self, who, seat, &mut result, op, || {
                authorized(seat, who, proof, &live)
            });
        }
        Ok(result)
    }
}

impl Context {
    pub(in crate::workspace::agent) fn attach(
        self,
        state: &mut DesktopState,
        who: &Session,
        seat: &Seat,
        data: &mut Value,
        op: &str,
        validate: impl Fn() -> Result<()>,
    ) {
        if validate().is_err() {
            return;
        }
        data["plan_hint"] = json!(
            "Use app plan for predictable steps. Use read for document text on controls with the Text interface. Send plans together for multiple results, one final result per Plan."
        );
        let mut map = self.id.as_deref().and_then(crate::map::info);
        let observed = state.scan.is_some() || self.target.is_empty() || op == "interrupted";
        let unseen = self.heading.as_ref().is_some_and(|name| {
            !map.as_ref().is_some_and(|m| {
                m["items"]
                    .as_array()
                    .is_some_and(|groups| groups.iter().any(|g| g["ancestors"][0] == *name))
            })
        });
        let initial = matches!(op, "launch" | "focus") && map.is_none();
        let mut view = None;
        if !observed
            && (self.web || initial || unseen || op == "shortcut" && map.is_none())
            && let Ok(page) = state.discover(
                who,
                "context",
                &self.target,
                (self.web, self.binding),
                seat,
                &validate,
            )
        {
            if validate().is_ok() {
                let updated = state
                    .context(who, None)
                    .and_then(|c| crate::map::info(c.id.as_deref()?));
                // A new command may fall beyond the first page of live controls.
                // Return the full updated Map when learning added context.
                if updated.is_none() || (unseen && updated == map) {
                    view = Some(page);
                }
                map = updated;
            }
            if view.is_none() {
                state.scan = None;
            }
        }
        if validate().is_err() {
            return;
        }
        if let Some(page) = view {
            data["observation"] = page;
        } else if let Some(info) = map {
            data["map_info"] = info;
        }
    }
}

impl DesktopState {
    pub(in crate::workspace) fn wait_context(
        &mut self,
        who: &Session,
        seat: &Seat,
        proof: &str,
        response: &mut Value,
        live: impl Fn() -> bool,
    ) {
        let context = self.context(who, None);
        self.scan = None;
        if let Some(c) = context {
            let mut data = json!({});
            c.attach(self, who, seat, &mut data, "interrupted", || {
                authorized(seat, who, proof, &live)
            });
            if data.get("map_info").is_some() {
                response["data"] = data;
            }
        }
    }
}
