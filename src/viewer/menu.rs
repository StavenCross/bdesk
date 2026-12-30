use super::{graphics::*, *};
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Command {
    Corner,
    Toggle,
    Panel,
    Take,
    Back,
    Pause,
    Stop,
    PersonalStop,
    PersonalBack,
    Resume,
}
pub(super) struct Menu {
    step: usize,
    x: usize,
    y: usize,
    pub rows: Vec<(Command, &'static str)>,
    pub hot: Option<Command>,
}
const W: usize = 230;

impl Menu {
    pub fn new(
        pos: (usize, usize),
        layout: &Layout,

        mine: bool,
        stopped: bool,
        paused: bool,
    ) -> Self {
        use Command::*;
        let mut rows = vec![(
            Toggle,
            if layout.mini {
                "Expand viewer"
            } else {
                "Compact view"
            },
        )];
        if !layout.mini && !stopped && !paused {
            rows.push(if mine {
                (Back, "Hand back")
            } else {
                (Take, "Take control")
            });
        }
        if stopped {
            rows.push((Resume, "Release stop"))
        } else {
            rows.push((Stop, "Stop desktop"))
        }

        rows.push((
            Pause,
            if paused {
                "Show desktop"
            } else {
                "Hide & stop desktop"
            },
        ));
        rows.push((PersonalStop, "Stop personal"));
        rows.push((PersonalBack, "Hand back personal"));
        if layout.mini {
            rows.push((Corner, "Move to next corner"));
        } else if layout.can_expand() {
            rows.push((
                Panel,
                if layout.panel {
                    "Hide panel"
                } else {
                    "Show panel"
                },
            ));
        }
        let step = if layout.mini { 30 } else { 36 };
        Self {
            step,
            x: pos.0.min(layout.width.saturating_sub(W + 8)),
            y: pos
                .1
                .min(layout.height.saturating_sub(rows.len() * step + 24)),
            rows,
            hot: None,
        }
    }
    pub fn at(&self, x: i16, y: i16) -> Option<Command> {
        let x = usize::try_from(x).ok()?;
        let y = usize::try_from(y).ok()?.checked_sub(self.y + 8)?;
        if !(self.x + 6..self.x + W - 6).contains(&x) {
            return None;
        }
        self.rows.get(y / self.step).map(|r| r.0)
    }
    pub fn draw(&self, c: &mut Canvas) {
        let h = self.rows.len() * self.step + 16;
        c.pill(self.x, self.y, W, h, 13, [88, 75, 67, 0]);
        c.pill(self.x + 1, self.y + 1, W - 2, h - 2, 12, [47, 37, 32, 0]);
        for (i, (op, label)) in self.rows.iter().enumerate() {
            let y = self.y + 8 + i * self.step;
            if Some(*op) == self.hot {
                c.pill(self.x + 7, y, W - 14, self.step, 7, [72, 57, 48, 0])
            }
            let color = if matches!(op, Command::Stop | Command::PersonalStop) {
                RED
            } else {
                INK
            };
            c.text(self.x + 18, y + 8, label, 15, color, self.x + W - 14);
        }
    }
}
impl Ui {
    pub(super) fn command(
        &mut self,
        cmd: Command,
        win: &mut Window,
        src: &mut Client,
        status: &mut Value,
        panel: &mut personal::Panel,
    ) -> Any<bool> {
        let req = match cmd {
            Command::Panel => {
                if !self.repainting && (status["mine"] != true || status["held"] == 0) {
                    self.expanded = !self.expanded;
                    self.ready = false;
                }
                return Ok(false);
            }
            Command::Corner => {
                if !win.mini {
                    return size::rotate_preview().map(|_| false);
                }
                win.move_corner()?;
                return Ok(false);
            }
            Command::Toggle => {
                if status["mine"] == true {
                    *status = src.request(Request::Return);
                    if status["mine"] == true {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            Command::Back => Request::Return,
            Command::Resume => {
                self.paused = false;
                Request::Back
            }
            Command::Take => Request::Claim,
            Command::Pause => {
                self.paused = !self.paused;
                if !self.paused {
                    return Ok(false);
                }
                Request::Stop
            }
            Command::Stop => Request::Stop,
            Command::PersonalStop | Command::PersonalBack => {
                panel.submit(cmd == Command::PersonalStop);
                return Ok(false);
            }
        };
        self.ready = false;
        *status = src.request(req);

        Ok(false)
    }
}
#[test]
fn resize_must_dismiss_the_old_menu() {
    let menu = Menu::new((24, 12), &Layout::new(1280, 720), false, false, false);
    assert_eq!(menu.at(45, 110), Some(Command::Stop));
    assert_eq!(menu.at(-1, 110), None);
    assert_eq!(menu.at(45, 182), Some(Command::PersonalStop));
}

#[test]
fn panel_menu_tracks_visible_state() {
    for (width, open, expected) in [
        (820, false, Some("Show panel")),
        (820, true, Some("Hide panel")),
        (639, false, None),
    ] {
        let layout = Layout::new(width, 520).with_panel(open);
        let menu = Menu::new((width, 52), &layout, false, false, false);
        let label = menu.rows.iter().map(|r| r.1).find(|s| s.ends_with("panel"));
        assert_eq!(label, expected);
    }
}
