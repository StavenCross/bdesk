// The same panel-local coordinates drive the icons and their click targets.
use super::{Command, Layout, PANEL, graphics::*};

const ACTIONS: [Command; 4] = [
    Command::Take,
    Command::Pause,
    Command::Toggle,
    Command::Corner,
];

impl Layout {
    pub(super) fn center_action(
        &self,
        x: i16,
        y: i16,
        mine: bool,
        stopped: bool,
        hidden: bool,
    ) -> Option<Command> {
        use Command::*;
        let x = (x as usize).checked_sub(self.width - PANEL)?;
        let y = (y as usize).checked_sub(self.bar)?;
        match (x, y) {
            (242..282, 70..110) if stopped => Some(Resume),
            (288..328, 70..110) if !stopped => Some(Stop),
            (242..282, 140..180) => Some(PersonalBack),
            (288..328, 140..180) => Some(PersonalStop),
            (18..338, 204..260) if (x - 18) % 81 < 77 => match ACTIONS[(x - 18) / 81] {
                Take if mine => Some(Back),
                Take if stopped || hidden => None,
                op => Some(op),
            },
            _ => None,
        }
    }
}

// Draw simple monochrome symbols without depending on the installed icon font.
pub(super) fn icons(canvas: &mut Canvas, mine: bool, hidden: bool, available: bool) {
    let left = canvas.1 - PANEL;
    let y = super::BAR + 222;
    for (i, action) in ACTIONS.iter().enumerate() {
        let x = left + 56 + i * 81;
        let ink = if i == 0 && !available {
            [135, 117, 110, 0]
        } else {
            INK
        };
        match action {
            Command::Take if mine => {
                canvas.rect(x - 8, y - 1, 16, 2, ink);
                for j in 0..7 {
                    canvas.rect(x - 9 + j, y - j, 3, 2, ink);
                    canvas.rect(x - 9 + j, y + j, 3, 2, ink);
                }
            }
            Command::Take => {
                for j in 0..15 {
                    canvas.rect(x - 6 + j / 4, y - 8 + j, 1 + j * 3 / 4, 1, ink);
                }
                for j in 0..7 {
                    canvas.rect(x + j / 2, y + 3 + j, 3, 1, ink);
                }
            }
            Command::Pause => {
                for j in 0..10 {
                    let dy = (36 - j * j * 36 / 100usize).isqrt();
                    for dx in [x - j, x + j] {
                        canvas.rect(dx, y - dy - 1, 2, 2, ink);
                        canvas.rect(dx, y + dy, 2, 2, ink);
                    }
                }
                canvas.pill(x - 2, y - 2, 5, 5, 2, ink);
                if !hidden {
                    for j in 0..18 {
                        canvas.rect(x - 9 + j, y - 9 + j, 3, 2, ink);
                    }
                }
            }
            Command::Toggle | Command::Corner => {
                canvas.pill(x - 11, y - 8, 22, 16, 3, ink);
                canvas.pill(x - 9, y - 6, 18, 12, 2, [62, 46, 37, 0]);
                if i == 2 {
                    canvas.rect(x, y, 8, 5, ink);
                } else {
                    for dx in [x - 7, x + 3] {
                        for dy in [y - 4, y + 1] {
                            canvas.rect(dx, dy, 5, 3, ink);
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
