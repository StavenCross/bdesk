//! Each page observes the current focused frame. No tree survives the query.
use super::*;
// Gecko wraps some browser dialogs in DOCUMENT_FRAME rather than DOCUMENT_WEB.
// Keep both behind explicit web queries, separate from browser chrome.
pub(super) fn web_document(role: u32, toolkit: &str) -> bool {
    role == 95 || (role == 82 && toolkit.eq_ignore_ascii_case("gecko"))
}
pub struct ControlPage {
    menus: Vec<(Object, String)>,
    pub controls: Vec<Control>,
    pub counts: [usize; 5],
    pub more_children: bool,
    pub next_child: Option<i32>,
    pub truncated: bool,
}

pub(super) fn bridge_candidate(toolkit: &str, role: u32, state: u32) -> bool {
    toolkit.eq_ignore_ascii_case("gtk") && role == 20 && state == 0
}

pub(super) fn bridge_host(role: u32, state: u32, sole_child: bool) -> bool {
    role == 39 && state & (VISIBLE | ENABLED) == VISIBLE | ENABLED && sole_child
}

impl Desktop {
    pub fn controls(&self, pid: u32) -> Result<Vec<Control>> {
        self.controls_on(pid, false)
    }
    pub fn controls_on(&self, pid: u32, dialog: bool) -> Result<Vec<Control>> {
        Ok(self.control_page(pid, dialog, false, 0)?.controls)
    }
    pub fn web_controls(&self, pid: u32, dialog: bool) -> Result<Vec<Control>> {
        Ok(self.control_page(pid, dialog, true, 0)?.controls)
    }
    pub fn control_page(
        &self,
        pid: u32,
        dialog: bool,
        web: bool,
        child_start: i32,
    ) -> Result<ControlPage> {
        self.explore(pid, dialog, web, child_start, None)
    }
    pub fn explore(
        &self,
        pid: u32,
        dialog: bool,
        web: bool,
        child_start: i32,
        path: Option<&[i32]>,
    ) -> Result<ControlPage> {
        let mut counts = [0; 5];
        let mut steps = path.unwrap_or_default().iter();
        let mut listing = false;
        let mut index = child_start;
        if child_start < 0 {
            return Err("invalid_offset");
        }
        let mut more_children = false;
        let app = self.application(pid, None)?;
        let window = self.frame_for(&app, web)?;
        // AT-SPI alert, dialog and file chooser must agree with the native surface.
        if matches!(role(&self.interface(&window, API)?)?, 2 | 16 | 19) != dialog {
            return Err("surface_changed");
        }
        let toolkit = self.toolkit_field(&app, "ToolkitName").unwrap_or_default();
        let enabled_flag = self.enabled_flag(&app, &toolkit);
        let mut bridge = None;
        let start = Some((0u32, std::sync::Arc::new(Vec::new())));
        let mut todo = VecDeque::from([(window.clone(), None, false, false, true, start)]);
        let mut menus = Vec::new();
        let mut found: Vec<Control> = Vec::new();
        let mut truncated = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        // Web documents may be larger than a native dialog. Preserve
        // results within a fixed budget and disclose partial searches.
        let limit = if web { 1024 } else { 512 };
        for _ in 0..limit {
            if std::time::Instant::now() > deadline {
                break;
            }
            let Some((node, parent, inside, in_batch, parent_enabled, map_parent)) =
                todo.pop_front()
            else {
                break;
            };
            counts[0] += 1;
            let slot = index;
            if listing {
                index = index.saturating_add(1);
            }
            if node.0 != window.0 {
                return Err("different_app");
            }
            let element = self.interface(&node, API)?;
            let r = role(&element)?;
            let document = web_document(r, &toolkit);
            let mut next_parent = map_parent
                .as_ref()
                .and_then(|(_, trail)| map_container(r, web || document, trail));
            if matches!(r, 40 | 92..=94 | 96) || (matches!(r, 82 | 95) && !(web && document)) {
                counts[1] += 1;
                continue;
            }
            let (state, mixed) = observed_flags(&element)?;
            if state & VISIBLE != VISIBLE {
                counts[2] += 1;
                if !web
                    && path.is_none()
                    && child_start == 0
                    && r == 41
                    && menus.len() < 20
                    && let Some((33 | 35, trail)) = &map_parent
                    && let [heading] = trail.as_slice()
                    && page::linked(&found, parent.as_ref(), heading)
                {
                    menus.push((node.clone(), heading.clone()));
                    continue;
                }
                // Flutter embeds its semantics in one panel below a stateless
                // GTK3 filler. Only enqueue that panel for normal visibility checks.
                if !web
                    && todo.is_empty()
                    && bridge.is_none()
                    && !dialog
                    && bridge_candidate(&toolkit, r, state)
                    && let Some(host) = parent.as_ref()
                    && children(&self.interface(&window, API)?)?.as_slice()
                        == std::slice::from_ref(host)
                    && let Ok(container) = self.interface(host, API)
                    && bridge_host(
                        role(&container)?,
                        flags(&container)?,
                        children(&container)?.as_slice() == std::slice::from_ref(&node),
                    )
                    && self
                        .toolkit_field(&app, "Version")
                        .is_ok_and(|v| v.starts_with("3."))
                    && let [panel] = children(&element)?.as_slice()
                    && panel.0 == window.0
                    && role(&self.interface(panel, API)?)? == 39
                {
                    // The panel takes the filler’s only slot in both directions.
                    if listing {
                        index = slot;
                    }
                    bridge = Some(Box::new([host.clone(), node.clone(), panel.clone()]));
                    todo.push_back((
                        panel.clone(),
                        Some(node.clone()),
                        inside,
                        in_batch,
                        parent_enabled,
                        None,
                    ));
                }
                continue;
            }
            let enabled = parent_enabled && state & enabled_flag != 0;
            let inside = inside || document;
            if path.is_some() && !listing {
                if matches!(r, 61 | 79) {
                    continue;
                }
                if let Some(&step) = steps.next() {
                    let child: Object = element
                        .call("GetChildAtIndex", &(step,))
                        .map_err(|_| "invalid_path")?;
                    todo.push_back((
                        child,
                        Some(node.clone()),
                        inside,
                        false,
                        enabled_flag != SENSITIVE || enabled,
                        next_parent.clone(),
                    ));
                } else {
                    listing = true;
                    let (rows, more) = self.branch_page(&node, child_start)?;
                    more_children = more;
                    todo.extend(rows.into_iter().map(|child| {
                        (
                            child,
                            Some(node.clone()),
                            inside,
                            false,
                            enabled_flag != SENSITIVE || enabled,
                            next_parent.clone(),
                        )
                    }));
                }
                continue;
            }
            let semantic = semantic_role(r, state);
            if semantic.is_none() {
                counts[3] += 1;
            }
            if listing || ((child_start == 0 || in_batch) && inside == web && semantic.is_some()) {
                let role = semantic.unwrap_or("unknown");
                let name = match self.control_name(&node, role) {
                    Ok(name) => name,
                    Err("name_get" | "name_type") if listing => String::new(),
                    Err(e) => return Err(e),
                };
                if listing || ordinary_name(role, &name) {
                    ancestry::observe(&mut next_parent, &name);
                    found.push(Control {
                        object: node.clone(),
                        native_id: r,
                        map_parent,
                        branch: path.map(|p| {
                            let mut v = p.to_vec();
                            v.push(slot);
                            v
                        }),
                        native_role: if listing {
                            element
                                .call::<_, _, String>("GetRoleName", &())
                                .ok()
                                .filter(|s| s.len() <= 80 && !s.chars().any(char::is_control))
                        } else {
                            None
                        },
                        inspected: None,
                        path_only: inside != web,
                        bridge: bridge.clone(),
                        window: window.clone(),
                        parent,
                        source: None,
                        web,
                        child_start,
                        truncated: false,
                        selected: (state & (1 << 22) != 0).then_some(state & (1 << 23) != 0),
                        expanded: (state & (1 << 9) != 0).then_some(state & (1 << 10) != 0),
                        role,
                        name,
                        enabled_flag,
                        enabled,
                        mixed,
                        checked: checked(r, state, enabled_flag),
                        focused: state & (1 << 12) != 0,
                    });
                } else {
                    // A name omitted for size or encoding may hide another match.
                    truncated |= !name.is_empty();
                    counts[4] += 1;
                }
            }
            if !listing && !matches!(r, 61 | 79) {
                let mut in_batch = in_batch;
                let nodes = if web || matches!(r, 31 | 55 | 65 | 66 | 98) {
                    let start = if in_batch { 0 } else { child_start };
                    let (nodes, more, large) = collection::batch(self, &node, 64, start)?;
                    more_children |= !in_batch && more;
                    in_batch |= large;
                    truncated |= more;
                    nodes
                } else {
                    children(&element)?
                };
                todo.extend(nodes.into_iter().map(|child| {
                    (
                        child,
                        Some(node.clone()),
                        inside,
                        in_batch,
                        enabled_flag != SENSITIVE || enabled,
                        next_parent.clone(),
                    )
                }));
            }
        }
        if !todo.is_empty() {
            if found.is_empty() && !more_children {
                return Err("traversal_limit");
            }
            truncated = true;
        }
        if self.active_frame(pid, web)? != window {
            return Err("window_changed");
        }
        let mut page = ControlPage::finish(found, truncated, more_children);
        page.counts = counts;
        page.menus = menus;
        // A slow provider can exhaust the read budget in the middle of a slice.
        if listing && (more_children || truncated) {
            if index <= child_start {
                return Err("traversal_limit");
            }
            page.next_child = Some(index);
        } else if more_children && !listing {
            page.next_child = Some(child_start.saturating_add(64));
        }
        Ok(page)
    }
}

mod page;
