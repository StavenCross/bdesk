mod brand;
mod client;
use bdesk::graphics;
mod center;
mod interaction;
mod menu;
mod paint;
mod personal;
mod shell;
mod size;
const PANEL: usize = 356;
const PASTE_HELP: &str = "Paste failed. Use text up to 128 KiB.";

mod window;
use crate::workspace::{
    service,
    view::{BYTES, Input, Request},
};
use client::Client;
use menu::{Command, Menu};
use serde_json::{Value, json};

use std::{
    thread,
    time::{Duration, Instant},
};

use window::Window;
use x11rb::{
    connection::{Connection, RequestConnection},
    properties::WmSizeHints,
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};
type Any<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BAR: usize = 52;
struct Layout {
    panel: bool,
    width: usize,
    height: usize,
    bar: usize,
    mini: bool,
    left: usize,
    top: usize,
    w: usize,
    h: usize,
    source: (usize, usize),
}
impl Layout {
    #[cfg(test)]
    fn new(w: usize, h: usize) -> Self {
        Self::fit(w, h, false, (1920, 1080))
    }
    fn fit(width: usize, height: usize, mini: bool, source: (usize, usize)) -> Self {
        let bar = if mini { 41 } else { BAR };
        let (sw, sh) = source;
        let w = width.min(height.saturating_sub(bar) * sw / sh);
        let h = w * sh / sw;
        Self {
            panel: false,
            width,
            height,
            bar,
            mini,
            source,
            w,
            h,
            left: (width - w) / 2,
            top: bar + height.saturating_sub(bar + h) / 2,
        }
    }
    fn can_expand(&self) -> bool {
        !self.mini && self.width >= 640 && self.height >= 400
    }
    fn with_panel(mut self, open: bool) -> Self {
        self.panel = open && self.can_expand();
        self
    }
    fn point(&self, x: i16, y: i16) -> Option<(i16, i16)> {
        if self.panel && x as usize >= self.width - PANEL {
            return None;
        }
        let x = usize::try_from(x).ok()?.checked_sub(self.left)?;
        let y = usize::try_from(y).ok()?.checked_sub(self.top)?;
        (x < self.w && y < self.h).then(|| {
            (
                (x * self.source.0 / self.w) as i16,
                (y * self.source.1 / self.h) as i16,
            )
        })
    }
}
#[test]
fn toolbar_and_letterbox_are_never_desktop_input() {
    let lay = Layout::new(1280, 900);
    assert_eq!(lay.point(630, 40), None);
    assert_eq!(lay.point(640, 93), None);
    assert_eq!(lay.point(640, 476), Some((960, 540)));
    assert_eq!(lay.point(-1, 476), None);
    assert_eq!(lay.point(1280, 476), None);
}
mod activation;
use activation::Activation;
pub fn run(mode: &str) -> crate::Result<Value> {
    let err = ("unavailable", "viewer_disconnected");
    let Some(activation) = Activation::open(Some(mode)).map_err(|_| err)? else {
        return Ok(json!({"viewer":"requested"}));
    };
    show(&mut Client::open(), mode, Some(activation)).map_err(|_| err)?;
    Ok(json!({"viewer":"closed"}))
}
pub(crate) fn automatic() {
    thread::spawn(|| {
        let mut c = Client::open();
        if c.connected() {
            let _ = show(&mut c, "auto", None);
        }
    });
}
fn show(src: &mut Client, mode: &str, mut owner: Option<Activation>) -> Any<()> {
    let auto = mode == "auto";
    let mut mini = mode != "full" && src.connected();
    let mut manual = mini && !auto;
    let mut open_center = false;
    let idle = Duration::from_secs(
        std::env::var("BDESK_IDLE_SECONDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|v| (1..=3600).contains(v))
            .unwrap_or(45),
    );
    let mut shell = shell::Shell::new()?;
    let mut status = src.request(Request::Status);
    let mut panel = personal::Panel::new();
    let mut recent = None::<Instant>;
    loop {
        if auto && mini && !manual {
            if !src.connected() {
                return Ok(());
            }
            if status["control"]["owner"] != "agent"
                || (!busy(&status) && recent.is_none_or(|t| t.elapsed() > Duration::from_secs(5)))
                || {
                    if owner.is_none() {
                        owner = Activation::open(None)?;
                    }
                    owner.is_none()
                }
            {
                owner = None;
                recent = None;
                thread::sleep(Duration::from_millis(110));
                status = src.request(Request::Status);
                continue;
            }
            recent = Some(Instant::now());
        }
        let mut win = Window::new(mini)?;
        let mut ui = Ui {
            expanded: std::mem::take(&mut open_center),
            ..Default::default()
        };

        let mut pixels = vec![];
        loop {
            if let Some(action) = owner.as_ref().and_then(Activation::next)
                && let Some((next, pinned)) =
                    activation::change(action, &win, src, &status, manual)?
            {
                if mini && next && !pinned {
                    if !auto {
                        return Ok(());
                    }
                    recent = None;
                }
                mini = next;
                manual = pinned;
                break;
            }
            let start = Instant::now();
            let shape = (1920, 1080);
            let layout = Layout::fit(win.width, win.height, mini, shape).with_panel(ui.expanded);

            use interaction::FrameAction;
            let change = ui.events(&mut win, &layout, src, &mut status, &mut panel)?;
            if matches!(change, FrameAction::Toggle | FrameAction::Close) {
                let toggle = change == FrameAction::Toggle;
                if !toggle && !auto {
                    return Ok(());
                }
                manual = false;
                recent = toggle.then(Instant::now);
                open_center = mini && ui.expanded;
                mini = if toggle { !mini } else { true };

                break;
            }
            let remaining = ui.idle(&status, Instant::now(), idle);
            if remaining == Some(0) {
                ui.ready = false;
                ui.activity = None;
                src.request(Request::IdleReturn);
            }
            status = src.request(if ui.paused {
                Request::Status
            } else {
                Request::Frame
            });
            if status["mine"] != true {
                ui.transfer = None;
            }
            if mini {
                if busy(&status) && status["control"]["owner"] == "agent" {
                    manual = false;
                }
                if ui.drag.is_some() || busy(&status) {
                    recent = Some(start)
                }
                if !manual
                    && (status["control"]["owner"] != "agent"
                        || recent.is_none_or(|t| t.elapsed() > Duration::from_secs(5)))
                {
                    if !auto {
                        return Ok(());
                    }
                    break;
                }
            }
            status["personal"] = panel.status().into();
            status["hidden"] = ui.paused.into();
            if status["mine"] == true && status["returnable"] == true {
                status["remaining"] = remaining.into();
            }
            // Paint the new geometry before processing any queued event under it.
            let layout = Layout::fit(win.width, win.height, mini, shape).with_panel(ui.expanded);
            ui.ready = ui.active
                && status["mine"] == true
                && status["in_flight"].is_null()
                && !src.image.is_empty();
            pixels.resize(layout.width * layout.height * 4, 0);
            layout.draw(
                &mut shell,
                &mut pixels,
                &src.image,
                &status,
                !ui.paused,
                ui.ready,
                if src.notice.is_empty() {
                    ui.transfer.unwrap_or("")
                } else {
                    &src.notice
                },
            );
            if win.mini {
                win.paint_grip(&mut graphics::Canvas(&mut pixels, layout.width))
            }
            if let Some(menu) = &ui.menu {
                menu.draw(&mut graphics::Canvas(&mut pixels, layout.width))
            }
            win.show(&pixels)?;
            // Discard clicks queued before the panel or context menu changed.
            if change == FrameAction::PanelChanged {
                ui.repainting = true;
                win.mark_repaint()?;
            }
            win.remember(false);
            let ms = if (mini || ui.paused) && ui.drag.is_none() {
                100
            } else {
                33
            };
            #[cfg(feature = "diagnostics")]
            crate::diagnostics::sample("viewer", Some((start, ms)));
            thread::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed()));
        }
    }
}
fn busy(s: &Value) -> bool {
    s["activity"].is_string() || s["in_flight"].is_string()
}
#[derive(Default)]
struct Ui {
    expanded: bool,
    repainting: bool,
    activity: Option<Instant>,
    transfer: Option<&'static str>,
    ready: bool,
    drag: Option<(i16, i16)>,

    active: bool,
    paused: bool,
    menu: Option<Menu>,
}
