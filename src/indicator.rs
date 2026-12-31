//! A click-through label on an explicitly named Wayland output.
//! No focus, reserved panel space or system pointer movement.
mod cursor;
pub use cursor::cursor;
use std::{io::Write, os::fd::AsFd};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool,
        wl_surface,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};
/// Shared hold time for the last confirmed agent position on either desktop.
pub const CURSOR_HOLD: std::time::Duration = std::time::Duration::from_secs(5);
const W: i32 = 244;
const H: i32 = 48;
const LOST: &str = "indicator_unavailable";
type Check<T> = Result<T, &'static str>;

mod gesture;
pub use gesture::{Endpoint, Glide};
mod label;
pub use label::{color, session_label};

fn pixels(label: &str, action: &str) -> Vec<u8> {
    let mut frame = vec![0; (W * H * 4) as usize];
    card(&mut frame, 0, W as usize, label, action);
    frame
}

fn card(frame: &mut [u8], left: usize, width: usize, label: &str, action: &str) {
    let mut c = crate::graphics::Canvas(frame, W as usize);
    let tint = color(label);
    c.pill(left, 0, width, 48, 15, [100, 74, 62, 255]);
    c.pill(left + 1, 1, width - 2, 46, 14, [43, 29, 25, 255]);
    c.pill(left + 10, 15, 18, 18, 9, [88, 59, 48, 255]);
    c.pill(left + 15, 20, 8, 8, 4, tint);
    let text = session_label(label, 19);
    let action = match action {
        "click" => "Click",
        "hover" => "Hover",
        "drag" => "Drag selection",
        "key" => "Key press",
        "type" | "insert" => "Entering text",
        "select" => "Selecting text",
        "append" => "Adding text",
        "save" => "Saving document",
        "close" => "Closing document",
        "new" => "Opening document",
        "reopen" => "Reopening document",
        "screen-check" => "Checking display",
        _ => action,
    };
    let limit = left + width - 6;
    c.text(left + 36, 3, &text, 14, [255, 248, 246, 255], limit);
    c.text(left + 36, 24, action, 13, tint, limit);
}

#[derive(Default)]
struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shell: Option<shell::ZwlrLayerShellV1>,
    shm: Option<wl_shm::WlShm>,
    outputs: Vec<(String, wl_output::WlOutput)>,
    configured: Option<bool>,
}
mod events;
pub use events::Live;
pub struct Badge {
    events: wayland_client::EventQueue<State>,
    state: State,
    connection: Connection,
    layer: layer::ZwlrLayerSurfaceV1,
    surface: wl_surface::WlSurface,
}
impl Badge {
    pub fn show(output: &str, label: &str, action: &str) -> Check<Self> {
        Self::at(output, label, action, None)
    }
    pub fn at(output: &str, label: &str, action: &str, mark: Option<Endpoint>) -> Check<Self> {
        let connection = Connection::connect_to_env().map_err(|_| LOST)?;
        let mut events = connection.new_event_queue();
        let q = events.handle();
        connection.display().get_registry(&q, ());
        let mut state = State::default();
        for _ in 0..2 {
            events.roundtrip(&mut state).map_err(|_| LOST)?;
        }
        let mut matches = state.outputs.iter().filter(|v| v.0 == output);
        let (_, screen) = matches.next().ok_or("indicator_output")?;
        if matches.next().is_some() {
            return Err("indicator_output");
        }
        let compositor = state.compositor.take().ok_or(LOST)?;
        let surface = compositor.create_surface(&q, ());
        let empty = compositor.create_region(&q, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();
        let layer = state
            .shell
            .take()
            .ok_or("layer_shell_missing")?
            .get_layer_surface(
                &surface,
                Some(screen),
                shell::Layer::Overlay,
                "bdesk".into(),
                &q,
                (),
            );
        layer.set_size(W as u32, H as u32);
        if let Some(mark) = mark {
            mark.place(&layer);
        } else {
            layer.set_anchor(layer::Anchor::Top | layer::Anchor::Right);
            layer.set_margin(16, 16, 0, 0);
        }
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
        surface.commit();
        events.roundtrip(&mut state).map_err(|_| LOST)?;
        if state.configured != Some(true) {
            return Err("indicator_not_configured");
        }
        let mut file = std::fs::File::from(
            rustix::fs::memfd_create("bdesk", rustix::fs::MemfdFlags::CLOEXEC).map_err(|_| LOST)?,
        );
        let frame = mark.map_or_else(|| pixels(label, action), |m| m.draw(label, action));
        file.write_all(&frame).map_err(|_| LOST)?;
        let pool = state
            .shm
            .take()
            .ok_or(LOST)?
            .create_pool(file.as_fd(), W * H * 4, &q, ());
        let buffer = pool.create_buffer(0, W, H, W * 4, wl_shm::Format::Argb8888, &q, ());
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, W, H);
        surface.commit();
        events.roundtrip(&mut state).map_err(|_| LOST)?;
        if state.configured != Some(true) {
            return Err("indicator_closed");
        }
        Ok(Self {
            connection,
            events,
            state,
            layer,
            surface,
        })
    }
}
impl Drop for Badge {
    fn drop(&mut self) {
        self.layer.destroy();
        self.surface.destroy();
        let _ = self.connection.flush();
    }
}

/// Verify the expected label in memory. No pixels or region contents leave the check.
pub fn visible(frame: &[u8], width: usize, label: &str, action: &str) -> bool {
    if width < W as usize + 16 || width > 8192 || frame.len() < 4 * width * (16 + H as usize) {
        return false;
    }
    let expected = pixels(label, action);
    // Compare both glyph masks to their own backgrounds. HDR and wide-gamut
    // composition can change the RGB values without moving any lettering.
    for top in [4, 25] {
        let mut sums = [0usize; 2];
        let mut count = [0usize; 2];
        let samples = (top..top + 16)
            .flat_map(|y| (36..W as usize - 14).map(move |x| (x, y)))
            .filter_map(|(x, y)| {
                let index = 4 * (y * W as usize + x);
                // Ignore antialiased edges. Only dark backing and solid ink are reliable.
                let sum = expected[index..index + 3]
                    .iter()
                    .map(|v| *v as usize)
                    .sum::<usize>();
                let ink = match sum {
                    0..=125 => 0,
                    410.. => 1,
                    _ => return None,
                };
                let offset = 4 * ((16 + y) * width + width - 16 - W as usize + x);
                Some((
                    ink,
                    frame[offset..offset + 3]
                        .iter()
                        .map(|v| *v as usize)
                        .sum::<usize>(),
                ))
            });
        for (ink, luma) in samples.clone() {
            sums[ink] += luma;
            count[ink] += 1;
        }
        if count.contains(&0) {
            return false;
        }
        let low = sums[0] / count[0];
        let high = sums[1] / count[1];
        if high < low + 80 {
            return false;
        }
        let mut hits = [0usize; 2];
        for (ink, luma) in samples {
            if usize::from(luma * 2 > low + high) == ink {
                hits[ink] += 1
            }
        }
        if (0..2).any(|i| hits[i] * 100 < count[i] * 95) {
            return false;
        }
    }
    true
}

#[test]
fn lettering_survives_output_color_conversion() {
    let width = 360;
    let mut image = vec![0; 360 * 72 * 4];
    let label = "Fixture";
    for (n, p) in pixels(label, "type").as_chunks::<4>().0.iter().enumerate() {
        let j = 4 * ((n / W as usize + 16) * width + n % W as usize + width - 16 - W as usize);
        for k in 0..3 {
            image[j + k] = p[k] / 2 + 36;
        }
    }
    assert!(visible(&image, width, label, "type"));
    assert!(!visible(&image, width, label, "save"));
    assert!(!visible(&vec![50; image.len()], width, label, "type"));
}
