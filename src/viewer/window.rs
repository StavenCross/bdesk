//! A preview is never managed or focused. Only an explicit expansion
//! creates a normal, keyboard-capable window.
use super::*;
use x11rb::{protocol::randr::ConnectionExt as _, rust_connection::RustConnection};

pub(super) struct Window {
    pub x: RustConnection,
    pub id: u32,
    gc: u32,
    pub protocols: u32,
    pub delete: u32,
    pub repainted: u32,
    pub width: usize,
    pub height: usize,
    pub mini: bool,
    pub(super) anchor_retry: bool,
    pub(super) changed: Option<Instant>,
    pub(super) screen: (u16, u16),
    pub(super) origin: (i16, i16),
    pub(super) corner: size::Corner,
    pub(super) root: u32,
}
impl Window {
    pub fn new(mini: bool) -> Any<Self> {
        let (x, index) = x11rb::connect(None)?;
        let screen = &x.setup().roots[index];
        if screen.root_depth != 24 {
            return Err("requires truecolor".into());
        }
        let id = x.generate_id()?;
        let gc = x.generate_id()?;
        let mask = EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::KEY_PRESS
            | EventMask::KEY_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::FOCUS_CHANGE
            | EventMask::LEAVE_WINDOW;
        let (mut left, mut top, mut width, mut height) =
            (0, 0, screen.width_in_pixels, screen.height_in_pixels);
        if let Ok(reply) = x.randr_get_monitors(screen.root, true)?.reply() {
            if let Some(m) = reply
                .monitors
                .iter()
                .find(|m| m.primary)
                .or_else(|| reply.monitors.first().filter(|_| reply.monitors.len() == 1))
            {
                (left, top, width, height) = (m.x, m.y, m.width, m.height)
            } else if mini {
                return Err("no primary".into());
            }
        }
        let (w, h) = if mini {
            (368u16, 248u16)
        } else if width > 2000 && height > 1180 {
            (1920, 1080 + BAR as u16)
        } else {
            (1280, 720 + BAR as u16)
        };
        let ((w, h), position) = size::initial(mini, (width, height), (w, h));
        let root = screen.root;
        let corner = size::Corner::from_position(position);
        let (px, py) = if mini {
            corner.place((left, top), (width, height), (w, h))
        } else {
            let (dx, dy) = position.unwrap_or_default();
            (
                left.saturating_add_unsigned(dx),
                top.saturating_add_unsigned(dy),
            )
        };
        x.create_window(
            24,
            id,
            screen.root,
            px,
            py,
            w,
            h,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new()
                .background_pixel(0x15171f)
                .override_redirect(u32::from(mini))
                .event_mask(mask),
        )?
        .check()?;
        x.create_gc(gc, id, &CreateGCAux::new())?;
        let title = if cfg!(feature = "diagnostics") {
            bdesk::package::LABEL
        } else if mini {
            "Bdesk Preview"
        } else {
            "Bdesk"
        };
        x.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        )?;
        x.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"bdesk\0Bdesk\0",
        )?;
        let icon = x.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
        x.change_property32(
            PropMode::REPLACE,
            id,
            icon,
            AtomEnum::CARDINAL,
            brand::icons(),
        )?
        .check()?;
        let delete = x.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        let repainted = x.intern_atom(false, b"_BDESK_REPAINTED")?.reply()?.atom;
        let protocols = x.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        x.change_property32(PropMode::REPLACE, id, protocols, AtomEnum::ATOM, &[delete])?;
        if !mini {
            WmSizeHints {
                position: position.map(|_| {
                    (
                        x11rb::properties::WmSizeHintsSpecification::UserSpecified,
                        i32::from(px),
                        i32::from(py),
                    )
                }),
                min_size: Some((640, 400)),
                ..Default::default()
            }
            .set_normal_hints(&x, id)?;
        }
        x.map_window(id)?;
        x.flush()?;
        Ok(Self {
            x,
            id,
            gc,
            protocols,
            repainted,
            delete,
            width: w as usize,
            height: h as usize,
            mini,
            anchor_retry: mini,
            screen: (width, height),
            origin: (left, top),
            corner,
            root,
            changed: None,
        })
    }
    // X orders this marker after the submitted pixels and all older input.
    pub fn mark_repaint(&self) -> Any<()> {
        let marker = ClientMessageEvent::new(32, self.id, self.repainted, [0u32; 5]);
        self.x
            .send_event(false, self.id, EventMask::NO_EVENT, marker)?
            .check()?;
        Ok(())
    }
    pub fn show(&self, frame: &[u8]) -> Any<()> {
        let rows = (self.x.maximum_request_bytes() - 64) / (self.width * 4);
        for (i, chunk) in frame.chunks(rows * self.width * 4).enumerate() {
            self.x.put_image(
                ImageFormat::Z_PIXMAP,
                self.id,
                self.gc,
                self.width as u16,
                (chunk.len() / (self.width * 4)) as u16,
                0,
                (i * rows) as i16,
                0,
                24,
                chunk,
            )?;
        }
        self.x.flush()?;
        Ok(())
    }
    pub fn shortcut(&self, k: &KeyPressEvent) -> Option<u8> {
        if !k.state.contains(KeyButMask::CONTROL)
            || k.state
                .intersects(KeyButMask::SHIFT | KeyButMask::MOD1 | KeyButMask::MOD4)
        {
            return None;
        }
        let mapping = self
            .x
            .get_keyboard_mapping(k.detail, 1)
            .ok()?
            .reply()
            .ok()?;
        u8::try_from(*mapping.keysyms.first()?).ok()
    }
}
