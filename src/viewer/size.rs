//! Remember offsets relative to the primary display, even if its origin changes.
use super::*;
use std::{env, fs, io::Write, path::PathBuf};

type Size = (u16, u16);

fn file(mini: bool) -> Option<PathBuf> {
    let base = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })?;
    Some(
        base.join(bdesk::package::PRIVATE)
            .join(if mini { "preview-size" } else { "viewer-size" }),
    )
}

fn read(mini: bool) -> Option<(Size, Option<Size>)> {
    let path = file(mini)?;
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > 32 {
        return None;
    }
    let s = fs::read_to_string(path).ok()?;
    let mut fields = s.split_whitespace();
    let pair = |field: &str| {
        let (a, b) = field.split_once('x')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    Some((pair(fields.next()?)?, fields.next().and_then(pair)))
}

fn save(mini: bool, w: usize, h: usize, position: Option<Size>) -> Any<()> {
    let path = file(mini).ok_or("no state directory")?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    write!(temp, "{w}x{h}")?;
    if let Some((x, y)) = position {
        write!(temp, " {x}x{y}")?;
    }
    temp.persist(path)?;
    Ok(())
}

fn bounds(mini: bool, (width, height): Size, (w, h): Size) -> Size {
    let (min_w, min_h, max_w, max_h) = if mini {
        (
            320,
            208,
            width.saturating_sub(28),
            height.saturating_sub(100),
        )
    } else {
        (640, 400, width, height)
    };
    (
        w.clamp(min_w, max_w.clamp(min_w, 8192)),
        h.clamp(min_h, max_h.clamp(min_h, 4320)),
    )
}

pub(super) fn initial(mini: bool, screen: Size, default: Size) -> (Size, Option<Size>) {
    let (size, position) = read(mini).unwrap_or((default, None));
    let size = bounds(mini, screen, size);
    if mini {
        return (size, position);
    }
    (
        size,
        position.map(|(x, y)| {
            (
                x.min(screen.0.saturating_sub(size.0)),
                y.min(screen.1.saturating_sub(size.1)),
            )
        }),
    )
}

// An anchored edge stays fixed when dragging the diagonally opposite grip.
#[derive(Clone, Copy)]
pub(super) struct Corner {
    left: bool,
    top: bool,
}
impl Corner {
    pub fn from_position(pos: Option<Size>) -> Self {
        let (x, y) = pos.unwrap_or_default();
        Self {
            left: x == 1,
            top: y == 1,
        }
    }
    pub fn place(self, origin: (i16, i16), screen: Size, size: Size) -> (i16, i16) {
        let dx = screen.0.saturating_sub(size.0);
        let dy = screen.1.saturating_sub(size.1);
        (
            origin.0.saturating_add_unsigned(if self.left {
                dx.min(28)
            } else {
                dx.saturating_sub(28)
            }),
            origin.1.saturating_add_unsigned(if self.top {
                dy.min(28)
            } else {
                dy.saturating_sub(100)
            }),
        )
    }
    pub fn grip(self, w: usize, h: usize, x: usize, y: usize) -> (usize, usize) {
        (
            if self.left { w - 1 - x } else { x },
            if self.top { h - 1 - y } else { y },
        )
    }
}
// A full window changes the next preview preference without moving itself.
pub(super) fn rotate_preview() -> Any<()> {
    let ((w, h), position) = read(true).unwrap_or(((368, 248), None));
    let corner = Corner::from_position(position);
    save(
        true,
        w.into(),
        h.into(),
        Some(((!corner.top).into(), corner.left.into())),
    )
}

impl Window {
    pub fn grip(&self, x: i16, y: i16) -> Option<(i16, i16)> {
        let (u, v) = self.corner.grip(
            self.width,
            self.height,
            usize::try_from(x).ok()?.min(self.width - 1),
            usize::try_from(y).ok()?.min(self.height - 1),
        );
        (u < 18 && v < 18).then_some((u as i16, v as i16))
    }
    pub fn move_corner(&mut self) -> Any<()> {
        self.corner = Corner {
            left: !self.corner.top,
            top: self.corner.left,
        };
        self.place((self.width as u16, self.height as u16))?;
        self.changed = Some(Instant::now());
        self.remember(true);
        Ok(())
    }
    // XWayland may deliver the former full window's position after mapping.
    // Correct a displaced preview once, without fighting later compositor policy.
    pub(super) fn restore_anchor(&mut self, event: &ConfigureNotifyEvent) -> Any<()> {
        let size = (event.width, event.height);
        if self.anchor_retry
            && self.corner.place(self.origin, self.screen, size) != (event.x, event.y)
        {
            self.anchor_retry = false;
            let actual = self.x.get_geometry(self.id)?.reply()?;
            let size = (actual.width, actual.height);
            if self.corner.place(self.origin, self.screen, size) != (actual.x, actual.y) {
                self.place(size)?;
            }
        }
        Ok(())
    }
    fn place(&self, (w, h): Size) -> Any<()> {
        let (x, y) = self.corner.place(self.origin, self.screen, (w, h));
        self.x.configure_window(
            self.id,
            &ConfigureWindowAux::new()
                .x(i32::from(x))
                .y(i32::from(y))
                .width(u32::from(w))
                .height(u32::from(h)),
        )?;
        self.x.flush()?;
        Ok(())
    }
    pub(super) fn drag(&self, offset: (i16, i16), x: i16, y: i16) -> Any<()> {
        let (ax, ay) = self.corner.place(self.origin, self.screen, (0, 0));
        let extent = |a: i16, b: i16, d: i16, forward: bool| {
            let delta = i32::from(b) - i32::from(a);
            ((if forward { delta + 1 } else { -delta }) + i32::from(d)).clamp(0, 65535) as u16
        };
        self.place(bounds(
            true,
            self.screen,
            (
                extent(ax, x, offset.0, self.corner.left),
                extent(ay, y, offset.1, self.corner.top),
            ),
        ))
    }
    fn position(&self) -> Option<Size> {
        if self.mini {
            return Some((self.corner.left.into(), self.corner.top.into()));
        }
        let root = self.root;
        let p = self
            .x
            .translate_coordinates(self.id, root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let atom = self
            .x
            .intern_atom(true, b"_NET_FRAME_EXTENTS")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let (mut x, mut y) = (
            p.dst_x.saturating_sub(self.origin.0),
            p.dst_y.saturating_sub(self.origin.1),
        );
        // Window managers normally place the outer frame, not its client.
        if atom != 0
            && let Ok(reply) = self
                .x
                .get_property(false, self.id, atom, AtomEnum::CARDINAL, 0, 4)
                .ok()?
                .reply()
            && let Some(mut values) = reply.value32()
        {
            x = x.saturating_sub(i16::try_from(values.next()?).ok()?);
            y = y.saturating_sub(i16::try_from(values.nth(1)?).ok()?);
        }
        Some((x.max(0) as u16, y.max(0) as u16))
    }
    // Coalesce resize storms. A read-only home must never disable the viewer.
    pub(super) fn remember(&mut self, closing: bool) {
        if self
            .changed
            .is_some_and(|t| closing || t.elapsed() >= Duration::from_millis(120))
        {
            self.changed = None;
            let _ = save(self.mini, self.width, self.height, self.position());
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.remember(true)
    }
}

#[test]
fn fitted_to_current_monitor() {
    assert_eq!(bounds(true, (1024, 768), (1500, 900)), (996, 668));
    assert_eq!(bounds(false, (1024, 768), (1600, 900)), (1024, 768));
    assert_eq!(bounds(true, (1920, 1080), (2, 4)), (320, 208));
}
