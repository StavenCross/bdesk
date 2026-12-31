//! Slint draws the controls. The desktop stays on the existing fast pixel path.
use super::*;
use slint::{
    ComponentHandle, Rgb8Pixel,
    platform::{
        self,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::rc::Rc;
slint::slint! { #[edition = "1.19"] export { Controls } from "shell.slint"; }

struct Adapter(Rc<MinimalSoftwareWindow>);
impl platform::Platform for Adapter {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}
pub(super) struct Shell {
    surface: Rc<MinimalSoftwareWindow>,
    controls: Controls,
    pixels: Vec<Rgb8Pixel>,
    pub(super) motion: (String, bdesk::indicator::Glide),
    enrollment: Enrollment,
}
impl Shell {
    pub fn new() -> Any<Self> {
        let surface = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        platform::set_platform(Box::new(Adapter(surface.clone())))?;
        let controls = Controls::new()?;
        controls.show()?;
        Ok(Self {
            surface,
            controls,
            pixels: vec![],
            motion: Default::default(),
            enrollment: Enrollment::default(),
        })
    }
    pub fn paint(
        &mut self,
        layout: &Layout,
        frame: &mut [u8],
        status: &Value,
        ready: bool,
        notice: &str,
    ) {
        let ui = &self.controls;
        let owner = status["control"]["owner"].as_str().unwrap_or("offline");
        let mine = status["mine"] == true;
        let name = match owner {
            "human" if ready => "You have control".into(),
            "human" if mine => "Settling".into(),
            "human" => "Another viewer".into(),
            "agent" => bdesk::indicator::session_label(
                status["control"]["label"].as_str().unwrap_or("Agent"),
                25,
            ),
            "paused" => "Available".into(),
            "stopped" => "Stopped".into(),
            _ => "Offline".into(),
        };
        let detail = if !notice.is_empty() {
            notice
        } else if let Some(reason) = status["loss"].as_str().filter(|s| !s.is_empty()) {
            crate::health::message(reason)
        } else if ready {
            "Click outside the viewer to return control."
        } else if owner == "stopped" {
            "Inspect the workspace before releasing Stop."
        } else if status["in_flight"].is_string() {
            "Waiting for the current action to finish."
        } else if owner == "human" && !mine {
            "Wait for the other viewer to hand back control."
        } else if mine {
            "Focus this viewer and wait for the green line before typing."
        } else if !matches!(owner, "agent" | "paused") {
            "Check the private desktop connection."
        } else if status["bytes"] != BYTES {
            "Wait for a fresh desktop frame before taking control."
        } else {
            "Click inside the private desktop to take control."
        };
        let personal = status["personal"].as_str().unwrap_or("Offline");
        ui.set_mini(layout.mini);
        ui.set_expanded(layout.panel);
        ui.set_can_expand(layout.can_expand());
        ui.set_mine(mine);
        ui.set_available(mine || (matches!(owner, "agent" | "paused") && status["bytes"] == BYTES));
        ui.set_owner(name.into());
        ui.set_workspace(
            if status["loss"] == "viewer_disconnected" {
                "Offline"
            } else if status["bytes"] == BYTES {
                "Live"
            } else {
                "Waiting"
            }
            .into(),
        );
        ui.set_personal(personal.into());
        ui.set_remaining(status["remaining"].as_u64().unwrap_or_default() as i32);
        ui.set_hidden_view(status["hidden"] == true);
        ui.set_agent_mode(match owner {
            "stopped" => 2,
            "human" | "paused" | "agent" => 1,
            _ => 0,
        });
        ui.set_personal_mode(match personal {
            "Stopped" | "Stopped · mismatch" => 2,
            "You" | "Agent" | "Available" | "Busy" => 1,
            _ => 0,
        });
        self.enrollment.update(layout.panel, ui);
        ui.set_detail(detail.into());
        ui.set_notice(if layout.panel { "" } else { notice }.into());
        let [b, g, r, _] = super::paint::stripe(owner, ready);
        ui.set_accent(slint::Color::from_rgb_u8(r, g, b));
        let width = layout.width;
        let height = if layout.panel {
            layout.height
        } else {
            layout.bar
        };
        let size = slint::PhysicalSize::new(width as u32, height as u32);
        if self.surface.size() != size {
            self.surface.set_size(size)
        }
        self.pixels.resize(width * height, Rgb8Pixel::default());
        self.surface.draw_if_needed(|renderer| {
            renderer.render(&mut self.pixels, width);
        });
        for y in 0..height {
            let start = y * width + if y < layout.bar { 0 } else { width - PANEL };
            let end = (y + 1) * width;
            for (dst, p) in frame[start * 4..end * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&self.pixels[start..end])
            {
                *dst = [p.b, p.g, p.r, 0];
            }
        }
    }
}

// Keep an unresponsive login service off the input loop. Refresh only while
// the panel is visible, with at most one metadata request in flight.
#[derive(Default)]
struct Enrollment {
    pending: Option<std::sync::mpsc::Receiver<Value>>,
    checked: Option<Instant>,
}
impl Enrollment {
    fn update(&mut self, open: bool, ui: &Controls) {
        if !open {
            self.checked = None;
            return;
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(data) => data,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => Value::Null,
            };
            self.pending = None;
            self.checked = Some(Instant::now());
            let step = |profile: &str| {
                result[profile]["next"]
                    .as_str()
                    .unwrap_or("Check the login and Secret Service.")
                    .into()
            };
            ui.set_private_step(step("private"));
            ui.set_personal_step(step("personal"));
            ui.set_private_entry(enrollment_text(&result["private"]).into());
            ui.set_personal_entry(enrollment_text(&result["personal"]).into());
        } else if self
            .checked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
        {
            if self.checked.is_none() {
                ui.set_private_step(Default::default());
                ui.set_personal_step(Default::default());
                ui.set_private_entry(Default::default());
                ui.set_personal_entry(Default::default());
            }
            let (tx, rx) = std::sync::mpsc::channel();
            self.pending = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(crate::health::enrollment());
            });
        }
    }
}
fn enrollment_text(status: &Value) -> &'static str {
    match status["state"].as_str() {
        Some("stored") => "",
        Some("missing") => "No entry found",
        Some("locked") => "Locked",
        Some("ambiguous") => "Duplicate entries",
        _ => "Check keyring",
    }
}

#[cfg(test)]
mod tests;
