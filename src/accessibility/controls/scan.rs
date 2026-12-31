//! Each page observes the current focused frame. No tree survives the query.
use super::*;
// Gecko wraps some browser dialogs in DOCUMENT_FRAME rather than DOCUMENT_WEB.
// Keep both behind explicit web queries, separate from browser chrome.
pub(super) fn web_document(role: u32, toolkit: &str) -> bool {
    role == 95 || (role == 82 && toolkit.eq_ignore_ascii_case("gecko"))
}
pub struct ControlPage {
    pub controls: Vec<Control>,
    pub more_children: bool,
    pub truncated: bool,
}

fn bridge_candidate(toolkit: &str, role: u32, state: u32) -> bool {
    toolkit.eq_ignore_ascii_case("gtk") && role == 20 && state == 0
}

fn bridge_host(role: u32, state: u32, sole_child: bool) -> bool {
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
        let mut todo = VecDeque::from([(window.clone(), None, false, false, true)]);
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
            let Some((node, parent, inside, in_batch, parent_enabled)) = todo.pop_front() else {
                break;
            };
            if node.0 != window.0 {
                return Err("different_app");
            }
            let element = self.interface(&node, API)?;
            let r = role(&element)?;
            let document = web_document(r, &toolkit);
            if matches!(r, 40 | 92..=94 | 96) || (matches!(r, 82 | 95) && !(web && document)) {
                continue;
            }
            let state = flags(&element)?;
            if state & VISIBLE != VISIBLE {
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
                    // The frame and host each have exactly one child.
                    bridge = Some(Box::new([host.clone(), node.clone(), panel.clone()]));
                    todo.push_back((
                        panel.clone(),
                        Some(node.clone()),
                        inside,
                        in_batch,
                        parent_enabled,
                    ));
                }
                continue;
            }
            let enabled = parent_enabled && state & enabled_flag != 0;
            let inside = inside || document;
            if (child_start == 0 || in_batch)
                && inside == web
                && let Some(role) = semantic_role(r, state)
            {
                let name = self.control_name(&node, role)?;
                if (matches!(
                    role,
                    "entry"
                        | "button"
                        | "checkbox"
                        | "toggle"
                        | "radio"
                        | "text"
                        | "table row"
                        | "table cell"
                        | "slider"
                        | "spin button"
                        | "combo box"
                        | "tree item"
                        | "list item"
                ) || !name.is_empty())
                    // Preserve web paragraphs up to the existing single-read limit.
                    && (name.len() <= 100 || (web && role == "label" && name.chars().count() <= 1024))
                    && !name.chars().any(char::is_control)
                {
                    found.push(Control {
                        object: node.clone(),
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
                        checked: checked(r, state, enabled_flag),
                        focused: state & (1 << 12) != 0,
                    });
                }
            }
            if !matches!(r, 61 | 79) {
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
        Ok(ControlPage::finish(found, truncated, more_children))
    }
}

impl ControlPage {
    // Empty pages still need a limit signal even when no control can carry it.
    pub(super) fn finish(mut controls: Vec<Control>, truncated: bool, more_children: bool) -> Self {
        if truncated {
            for c in &mut controls {
                c.truncated = true;
            }
        }
        Self {
            controls,
            more_children,
            truncated,
        }
    }
}

#[test]
fn flutter_bridge_requires_a_stateless_gtk_filler() {
    assert!(bridge_candidate("gtk", 20, 0));
    assert!(!bridge_candidate("Qt", 20, 0));
    assert!(!bridge_candidate("gtk", 20, ENABLED));
    assert!(!bridge_candidate("gtk", 39, 0));
}

#[test]
fn bridge_requires_the_original_visible_host() {
    let host = VISIBLE | ENABLED;
    assert!(bridge_host(39, host, true));
    assert!(!bridge_host(39, ENABLED, true));
    assert!(!bridge_host(39, host, false));
    assert!(!bridge_host(20, host, true));
}
