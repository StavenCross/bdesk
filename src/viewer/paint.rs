use super::{graphics::*, *};

pub(super) fn stripe(owner: &str, ready: bool) -> Color {
    match owner {
        "human" if ready => ACCENT,
        "agent" => [255, 189, 119, 0],
        "stopped" => RED,
        _ => MUTED,
    }
}
impl Layout {
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        shell: &mut shell::Shell,
        frame: &mut [u8],
        image: &[u8],
        status: &Value,
        view: bool,
        ready: bool,
        notice: &str,
    ) {
        let mut c = Canvas(frame, self.width);
        let (sw, sh) = self.source;

        let owner = status["control"]["owner"].as_str().unwrap_or("offline");
        let label = status["control"]["label"].as_str().unwrap_or("");
        if owner != "agent" || !view || shell.motion.0 != label {
            shell.motion = (label.to_owned(), Default::default());
        }
        let color = stripe(owner, ready);
        if !view {
            c.0.fill(0);
        } else if image.len() != sw * sh * 4
            || self.w != self.width
            || self.h + self.bar != self.height
        {
            c.0.as_chunks_mut::<4>().0.fill([29, 18, 16, 0])
        }
        if view && image.len() == sw * sh * 4 {
            if self.w == sw && self.h == sh && self.width == sw {
                let i = self.top * self.width * 4;
                c.0[i..i + image.len()].copy_from_slice(image)
            } else {
                let pixels = c.0.as_chunks_mut::<4>().0;
                let source = image.as_chunks::<4>().0;
                for y in 0..self.h {
                    let row = (y * sh / self.h) * sw;
                    let dest = (y + self.top) * self.width + self.left;
                    for x in 0..self.w {
                        pixels[dest + x] = source[row + x * sw / self.w];
                    }
                }
            }
            if owner == "agent" {
                self.pointer(&mut c, status, label, &mut shell.motion.1);
            }
        } else if view {
            let y = self.height / 2;
            c.rect(
                0,
                self.bar,
                self.width,
                self.height.saturating_sub(self.bar),
                [26, 20, 17, 0],
            );
            let (title, step) = if status["loss"] == "viewer_disconnected" {
                ("Private desktop offline", notice)
            } else {
                (
                    "Waiting for workspace",
                    "The live view appears when work starts.",
                )
            };
            let edge = if self.panel {
                self.width.saturating_sub(PANEL)
            } else {
                self.width
            };
            c.text(32, y, title, 21, INK, edge);
            c.text(32, y + 38, step, 15, MUTED, edge);
        }
        shell.paint(self, c.0, status, ready, notice);
        if self.panel {
            center::icons(
                &mut c,
                status["mine"] == true,
                !view,
                ready || matches!(owner, "agent" | "paused"),
            );
        }
        let middle = self.bar / 2;
        brand::header(&mut c, middle);
        let right = self.width.saturating_sub(24);
        for i in 0..3 {
            c.pill(right - 9 + i * 7, middle - 2, 4, 4, 2, INK)
        }
        let x = right - 43;
        for i in 0..2 {
            let j = if self.mini { 12 * i } else { 12 * (1 - i) };
            c.rect(x + j, middle - 7 + 12 * i, 7, 2, INK);
            c.rect(x + j + 5 * i, middle - 7 + 7 * i, 2, 7, INK);
        }
        c.rect(0, self.bar - 2, self.width, 2, color);
        if self.mini {
            c.rect(0, self.bar, 2, self.height - self.bar, color);
            c.rect(self.width - 2, self.bar, 2, self.height - self.bar, color);
            c.rect(0, self.height - 2, self.width, 2, color);
        }
    }
    fn pointer(
        &self,
        c: &mut Canvas,
        status: &Value,
        label: &str,
        glide: &mut bdesk::indicator::Glide,
    ) {
        let (Some(px), Some(py)) = (
            status["pointer"]["x"].as_u64(),
            status["pointer"]["y"].as_u64(),
        ) else {
            return;
        };
        if px >= 1920 || py >= 1080 {
            return;
        }
        let (px, py) = glide.sample((px as i32, py as i32), std::time::Instant::now());
        let x = self.left + px as usize * self.w / 1920;
        let y = self.top + py as usize * self.h / 1080;
        let color = bdesk::indicator::color(label);
        let badge = bdesk::indicator::session_label(label, 19);
        let flip = (x + 196 > self.left + self.w, y + 45 > self.top + self.h);
        let left = if flip.0 {
            x.saturating_sub(196)
        } else {
            x + 26
        };
        let top = if flip.1 {
            y.saturating_sub(41).max(self.bar)
        } else {
            y + 12
        };
        c.pill(left, top, 170, 28, 12, [100, 74, 62, 0]);
        c.pill(left + 1, top + 1, 168, 26, 11, [43, 29, 25, 0]);
        c.pill(left + 9, top + 10, 8, 8, 4, color);
        c.text(left + 23, top + 5, &badge, 13, INK, left + 166);
        bdesk::indicator::cursor(c, label, (x, y), flip);
    }
}

#[test]
fn cursor_matches_scaled_content_and_disappears_on_takeover() {
    let mut shell = shell::Shell::new().unwrap();
    for view in [
        Layout::new(960, 700),
        Layout::fit(352, 239, true, (1920, 1080)),
    ] {
        let mut frame = vec![0; 4 * view.width * view.height];
        let image = vec![0; 1920 * 1080 * 4];
        let mut status = serde_json::json!({"activity":null,"control":{"owner":"agent","label":"Fixture"},"pointer":{"x":960,"y":540}});
        let offset = 4 * ((view.top + view.h / 2) * view.width + view.left + view.w / 2);
        view.draw(&mut shell, &mut frame, &image, &status, true, false, "");
        assert_eq!(
            frame[offset..offset + 4],
            bdesk::indicator::color("Fixture")
        );
        status["control"]["owner"] = "human".into();
        view.draw(&mut shell, &mut frame, &image, &status, true, false, "");
        assert_eq!(frame[offset..offset + 4], [0; 4]);
    }
}
#[test]
fn paste_notice_never_covers_a_click_target() {
    let mut shell = shell::Shell::new().unwrap();
    let v = Layout::new(880, 540);
    let mut canvas = vec![0; 880 * 540 * 4];
    let frame = vec![0; 1920 * 1080 * 4];
    let mut render = |notice: &str| {
        v.draw(
            &mut shell,
            &mut canvas,
            &frame,
            &json!({}),
            true,
            false,
            notice,
        );
        canvas.clone()
    };
    let normal = render("");
    let warning = render(PASTE_HELP);
    // A truncated suffix would hide the unit at the smallest viewer width.
    assert!(warning != render(&PASTE_HELP.replace("KiB", "MiB")));
    for y in 0..BAR {
        assert!(
            normal[880 * y * 4..(880 * y + 285) * 4] == warning[880 * y * 4..(880 * y + 285) * 4]
        );
        let area = (880 * y + 648) * 4..(880 * y + 880) * 4;
        assert!(normal[area.clone()] == warning[area]);
    }
    assert!(normal[880 * BAR * 4..] == warning[880 * BAR * 4..]);
    assert!(normal != warning);
}
#[test]
fn header_tracks_owner_loss_and_session() {
    let mut shell = shell::Shell::new().unwrap();
    let mut draw = |owner: &str, label: &str, loss: &str| {
        let mut pixels = vec![0; 880 * 540 * 4];
        let status = json!({"control":{"owner":owner,"label":label},"loss":loss});
        Layout::new(880, 540).with_panel(true).draw(
            &mut shell,
            &mut pixels,
            &[],
            &status,
            true,
            false,
            "",
        );
        pixels
    };
    assert!(draw("agent", "Profile · 12345670", "") != draw("agent", "Profile · 12345671", ""));
    assert!(draw("human", "", "") != draw("human", "", "private_registry_lost"));
}

impl Window {
    pub fn paint_grip(&self, c: &mut Canvas) {
        for span in [5, 10] {
            for i in 0..span {
                let (x, y) = self
                    .corner
                    .grip(self.width, self.height, 3 + i, 3 + span - i);
                c.rect(x, y, 2, 2, MUTED);
            }
        }
    }
}
