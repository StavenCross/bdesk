//! Resolve the selected combo's items only on request. A closed popup can
//! expose hidden options. They are eligible only for native selection.
use super::*;
const MISSING: &str = "options_unavailable";
const SELECT: &str = "org.a11y.atspi.Selection";

#[derive(PartialEq, Clone)]
pub(super) struct OptionSource {
    combo: Box<Control>,
    selectable: bool,
    index: i32,
}

pub(super) const OPTION_LIMIT: i32 = 32;
fn one_container<T>(containers: &[T], more: bool) -> Result<&T> {
    match containers {
        [only] if !more => Ok(only),
        _ => Err(MISSING),
    }
}
impl Desktop {
    // Never treat the first visible container as unique after a partial scan.
    pub(super) fn option_container(&self, c: &Control) -> Result<Object> {
        let (nodes, more) = bounded(self, &c.object, 16)?;
        let mut containers = Vec::new();
        for node in nodes {
            if node.0 != c.object.0 {
                return Err("different_app");
            }
            if matches!(role(&self.interface(&node, API)?)?, 31 | 33 | 98) {
                containers.push(node);
            }
        }
        one_container(&containers, more).cloned()
    }
    pub fn options(&self, pid: u32, c: &Control) -> Result<Vec<Control>> {
        if c.role != "combo box" {
            return Err(MISSING);
        }
        self.confirmed(pid, c)?;
        let container = &self.option_container(c)?;
        let container_enabled = c.enabled_flag != SENSITIVE
            || flags(&self.interface(container, API)?)? & SENSITIVE != 0;
        // Selecting a popup list child may only move its highlight. A
        // committed choice requires Selection on the combo itself.
        let interfaces: Vec<String> = self
            .interface(&c.object, API)?
            .call("GetInterfaces", &())
            .map_err(|_| MISSING)?;
        let selectable = interfaces.iter().any(|i| i == SELECT);
        let selection = self.interface(&c.object, SELECT)?;
        let (nodes, mut truncated) = bounded(self, container, OPTION_LIMIT)?;
        let mut out = Vec::new();
        for (i, node) in nodes.into_iter().enumerate() {
            if node.0 != c.object.0 {
                return Err("different_app");
            }
            let element = self.interface(&node, API)?;
            if !matches!(role(&element)?, 32 | 35 | 56) {
                continue;
            }
            let name = self.name(&node)?;
            if !ControlPage::include_name("option", &name, &mut truncated) {
                continue;
            }
            let state = flags(&element)?;
            let index = i as i32;
            let selected = if selectable {
                selection
                    .call::<_, _, bool>("IsChildSelected", &(index,))
                    .ok()
            } else {
                None
            };
            out.push(Control {
                object: node.clone(),
                native_id: 0,
                map_parent: None,
                branch: None,
                native_role: None,
                inspected: None,
                path_only: false,
                bridge: c.bridge.clone(),
                window: c.window.clone(),
                parent: Some(container.clone()),
                source: Some(OptionSource {
                    combo: Box::new(c.clone()),
                    selectable,
                    index,
                }),
                selected,
                expanded: None,
                role: "option",
                name,
                enabled_flag: c.enabled_flag,
                enabled: container_enabled && state & c.enabled_flag != 0,
                checked: false,
                mixed: false,
                focused: false,
                web: c.web,
                child_start: c.child_start,
                truncated: false,
            });
        }
        self.confirmed(pid, c)?;
        if out.is_empty() {
            return Err(MISSING);
        }
        Ok(ControlPage::finish(out, truncated, false).controls)
    }

    pub(super) fn choose_option(
        &self,
        pid: u32,
        c: &Control,
        check: impl Fn() -> Result<()>,
        lease: impl Fn() -> Result<()>,
    ) -> Result<()> {
        let src = c.source.as_ref().ok_or(MISSING)?;
        if !src.selectable {
            return Err("combo_selection_unavailable");
        }
        if !c.enabled {
            return Err("control_changed");
        }
        // Rebuild the same bounded list and compare object, chooser and position.
        let current = self.options(pid, &src.combo)?;
        if !current
            .iter()
            .any(|item| item.enabled && item.same_control(c) && item.source == c.source)
        {
            return Err("control_changed");
        }
        let selection = self.interface(&src.combo.object, SELECT)?;
        let parent = self.interface(c.parent.as_ref().ok_or(MISSING)?, API)?;
        let index = super::native::selection_index(
            check,
            || {
                let item: Object = parent
                    .call("GetChildAtIndex", &(src.index,))
                    .map_err(|_| MISSING)?;
                (item == c.object)
                    .then_some(src.index)
                    .ok_or("control_changed")
            },
            lease,
        )?;
        let accepted: bool = selection
            .call("SelectChild", &(index,))
            .map_err(|_| "unknown")?;
        accepted.then_some(()).ok_or("declined")
    }
}

impl Control {
    pub fn option_selectable(&self) -> Option<bool> {
        self.source.as_ref().map(|src| src.selectable)
    }
}

#[test]
fn usability_combo_probe_requires_one_container() {
    assert!(one_container::<u8>(&[], false).is_err());
    assert!(one_container(&[1, 2], false).is_err());
    assert!(one_container(&[1], true).is_err());
    assert_eq!(one_container(&[1], false), Ok(&1));
    assert_eq!(OPTION_LIMIT, 32);
}
