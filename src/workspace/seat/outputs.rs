//! Detect output changes even if geometry returns to its old values between
//! requests. KDE primary selection and containment are still checked at dispatch.
use super::{Result, Seat};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    protocol::{wl_output, wl_registry},
};

#[derive(Default)]
struct Outputs {
    bound: Vec<(u32, wl_output::WlOutput)>,
    seat: Option<Seat>,
}
impl Outputs {
    fn changed(&self) {
        if let Some(seat) = &self.seat {
            seat.session_changed()
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, ()> for Outputs {
    fn event(
        s: &mut Self,
        r: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => {
                s.changed();
                if version >= 2 {
                    let output = r.bind::<wl_output::WlOutput, _, _>(name, version.min(4), q, ());
                    s.bound.push((name, output));
                }
            }
            wl_registry::Event::GlobalRemove { name }
                if let Some(i) = s.bound.iter().position(|(id, _)| *id == name) =>
            {
                let (_, output) = s.bound.swap_remove(i);
                if output.version() >= 3 {
                    output.release()
                }
                s.changed();
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for Outputs {
    fn event(
        s: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_output::Event::Done) {
            s.changed()
        }
    }
}
impl Seat {
    pub fn monitor_outputs(&self) -> Result<()> {
        let error = ("unavailable", "output_signal_unavailable");
        let connection = Connection::connect_to_env().map_err(|_| error)?;
        let mut queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut outputs = Outputs::default();
        // Consume registry discovery and initial output batches before checkout.
        queue.roundtrip(&mut outputs).map_err(|_| error)?;
        queue.roundtrip(&mut outputs).map_err(|_| error)?;
        if outputs.bound.is_empty() {
            return Err(error);
        }
        outputs.seat = Some(self.clone());
        std::thread::spawn(move || {
            while queue.blocking_dispatch(&mut outputs).is_ok() {}
            if let Some(seat) = outputs.seat {
                seat.monitor_failed("output_signal_lost")
            }
        });
        Ok(())
    }
}
