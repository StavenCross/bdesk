//! A closed or incompatible layer stays invalid for its entire lifetime.
use super::*;

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        r: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" if version >= 4 => s.compositor = Some(r.bind(name, 4, q, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, q, ())),
                "zwlr_layer_shell_v1" => s.shell = Some(r.bind(name, 1, q, ())),
                "wl_output" if version >= 4 => {
                    r.bind::<wl_output::WlOutput, _, _>(name, 4, q, ());
                }
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        s: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            s.outputs.push((name, output.clone()))
        }
    }
}
impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        s: &mut Self,
        l: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                l.ack_configure(serial);
                s.configured =
                    Some(s.configured != Some(false) && width == W as u32 && height == H as u32)
            }
            layer::Event::Closed => s.configured = Some(false),
            _ => {}
        }
    }
}
delegate_noop!(State:ignore wl_compositor::WlCompositor);
delegate_noop!(State:ignore wl_shm::WlShm);
delegate_noop!(State:ignore wl_shm_pool::WlShmPool);
delegate_noop!(State:ignore wl_region::WlRegion);
delegate_noop!(State:ignore wl_surface::WlSurface);
delegate_noop!(State:ignore wl_buffer::WlBuffer);
delegate_noop!(State:ignore shell::ZwlrLayerShellV1);

impl Badge {
    // This connection belongs only to the badge. Drain pending events without
    // waiting for a compositor round trip on the operator path.
    pub fn current(&mut self) -> bool {
        use wayland_client::backend::WaylandError;
        if self.state.configured != Some(true) {
            return false;
        }
        if let Some(read) = self.events.prepare_read() {
            match read.read() {
                Ok(_) => (),
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                Err(_) => {
                    self.state.configured = Some(false);
                    return false;
                }
            }
        }
        if self.events.dispatch_pending(&mut self.state).is_err()
            || self.connection.flush().is_err()
        {
            self.state.configured = Some(false);
        }
        self.state.configured == Some(true)
    }
}

// A cached label cannot keep a surface alive after the monitor drops it.
#[derive(Default)]
pub struct Live(std::sync::Weak<std::sync::Mutex<Badge>>);
impl Live {
    pub fn new(owner: &std::sync::Arc<std::sync::Mutex<Badge>>) -> Self {
        Self(std::sync::Arc::downgrade(owner))
    }
    pub fn check(&self) -> Check<()> {
        let owner = self.0.upgrade().ok_or(LOST)?;
        let mut badge = owner.try_lock().map_err(|_| LOST)?;
        badge.current().then_some(()).ok_or(LOST)
    }
}
