use super::*;
impl ControlPage {
    // A hidden name can invalidate uniqueness even when other rows matched.
    pub(in crate::accessibility::controls) fn include_name(
        role: &str,
        name: &str,
        partial: &mut bool,
    ) -> bool {
        let keep =
            ordinary_name(role, name) && (role != "option" || !name.chars().any(char::is_control));
        *partial |= !keep && !name.is_empty();
        keep
    }
    pub fn has_menu_popups(&self) -> bool {
        !self.menus.is_empty()
    }
    // Empty pages still need a limit signal even when no control can carry it.
    pub(in crate::accessibility::controls) fn finish(
        mut controls: Vec<Control>,
        truncated: bool,
        more_children: bool,
    ) -> Self {
        if truncated {
            for c in &mut controls {
                c.truncated = true;
            }
        }
        Self {
            menus: vec![],
            controls,
            counts: [0; 5],
            more_children,
            next_child: None,
            truncated,
        }
    }
}

// Only labels cross this boundary. Hidden nodes can never become references.
impl Desktop {
    pub fn menu_labels(&self, page: &ControlPage) -> Vec<(String, &'static str, String)> {
        let mut labels = Vec::new();
        let until = std::time::Instant::now() + Duration::from_millis(150);
        for (popup, heading) in &page.menus {
            if std::time::Instant::now() >= until || page.controls.len() + labels.len() >= 250 {
                break;
            }
            let Ok((rows, _)) = bounded(self, popup, 64) else {
                continue;
            };
            for row in rows {
                if std::time::Instant::now() >= until || page.controls.len() + labels.len() >= 250 {
                    return labels;
                }
                if row.0 == popup.0
                    && let Ok(proxy) = self.interface(&row, API)
                    && let Ok(r @ (33 | 35)) = role(&proxy)
                    && let Some(kind) = kind(r)
                    && let Ok(name) = self.control_name(&row, kind)
                    && !name.is_empty()
                {
                    labels.push((heading.clone(), kind, name));
                }
            }
        }
        labels
    }
}

pub(super) fn linked(found: &[Control], parent: Option<&Object>, heading: &str) -> bool {
    found.iter().any(|c| {
        parent == Some(&c.object)
            && ancestry::direct_menu(
                c.role_id(),
                c.map_parent.as_ref().map(|p| p.0),
                &c.name,
                heading,
            )
    })
}

#[test]
fn usability_scan_preserves_long_names_and_reports_omissions() {
    for role in ["button", "option"] {
        let long = format!("{} Summary", "語".repeat(1016));
        let mut partial = false;
        let names = ["Export", &long, &"x".repeat(1025)];
        let kept = names
            .into_iter()
            .filter(|n| ControlPage::include_name(role, n, &mut partial))
            .map(|n| row(role, n))
            .collect();
        let page = ControlPage::finish(kept, partial, false);
        assert!(page.truncated);
        assert_eq!(page.controls.len(), 2);
        assert!(page.controls.iter().all(|c| c.truncated));
        let found = page
            .controls
            .iter()
            .find(|c| c.name.ends_with(" Summary"))
            .unwrap();
        assert_eq!(found.name, long);
    }
}

#[cfg(test)]
fn row(role: &'static str, name: &str) -> Control {
    let object: Object = (
        ":1.1".into(),
        OwnedObjectPath::try_from("/fixture").unwrap(),
    );
    Control {
        object: object.clone(),
        window: object,
        native_id: 0,
        map_parent: None,
        branch: None,
        native_role: None,
        path_only: false,
        inspected: None,
        bridge: None,
        parent: None,
        source: None,
        web: false,
        truncated: false,
        child_start: 0,
        selected: None,
        expanded: None,
        role,
        name: name.into(),
        enabled_flag: ENABLED,
        enabled: true,
        checked: false,
        mixed: false,
        focused: false,
    }
}
