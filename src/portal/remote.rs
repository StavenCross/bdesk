//! Foreground events use the portal's logical desktop coordinates.
//! Never request pixels from the combined input stream.
use super::*;

pub struct Remote {
    grant: Grant,
    node: u32,
    display: Monitor,
}
fn remote(bus: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(
        bus,
        SERVICE,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.RemoteDesktop",
    )
}
impl Remote {
    pub fn connect(
        display: Monitor,
        desktop: (i32, i32),
        pending: impl FnOnce(),
        auth: &dyn Fn() -> Check<()>,
    ) -> Check<Self> {
        let bus = zbus::blocking::connection::Builder::session()
            .map_err(|_| "bus")?
            .method_timeout(std::time::Duration::from_secs(3))
            .build()
            .map_err(|_| "bus")?;
        let mut response = request(
            &bus,
            "create",
            |mut opts| {
                opts.insert("session_handle_token", Value::from("foreground"));
                remote(&bus)?.call("CreateSession", &(opts,))
            },
            || {},
            auth,
        )?;
        let path = String::try_from(response.remove("session_handle").ok_or("handle")?)
            .map_err(|_| "handle")?;
        let grant = Grant {
            bus,
            session: OwnedObjectPath::try_from(path).map_err(|_| "session")?,
        };
        let Grant { bus, session } = &grant;
        request(
            bus,
            "devices",
            |mut opts| {
                Permission::Control.request(&mut opts);
                opts.insert("types", Value::from(3u32));
                remote(bus)?.call("SelectDevices", &(session, opts))
            },
            || {},
            auth,
        )?;
        request(
            bus,
            "sources",
            |mut opts| {
                opts.insert("types", Value::from(1u32));
                opts.insert("multiple", Value::from(false));
                cast(bus)?.call("SelectSources", &(session, opts))
            },
            || {},
            auth,
        )?;
        let mut response = request(
            bus,
            "start",
            |opts| remote(bus)?.call("Start", &(session, "", opts)),
            pending,
            auth,
        )?;
        if response
            .remove("devices")
            .and_then(|v| u32::try_from(v).ok())
            != Some(3)
        {
            return Err("missing_devices");
        }
        let mut streams =
            Vec::<(u32, Props)>::try_from(response.remove("streams").ok_or("no_stream")?)
                .map_err(|_| "streams")?;
        if streams.len() != 1 {
            return Err("ambiguous_stream");
        }
        let (node, mut data) = streams.pop().unwrap();
        let size =
            <(i32, i32)>::try_from(data.remove("size").ok_or("size")?).map_err(|_| "size")?;
        let position = data
            .remove("position")
            .map(<(i32, i32)>::try_from)
            .transpose()
            .map_err(|_| "position")?;
        if size != desktop || position.is_some_and(|p| p != (0, 0)) {
            return Err("wrong_monitor");
        }
        Permission::Control.save(&mut response);
        auth()?;
        Ok(Self {
            grant,
            node,
            display,
        })
    }

    pub fn motion(&self, [x, y]: [u32; 2]) -> Check<()> {
        let (w, h) = self.display.size;
        if x >= w as u32 || y >= h as u32 {
            return Err("outside_primary");
        }
        let (left, top) = self.display.position;
        remote(&self.grant.bus)
            .map_err(|_| "portal")?
            .call(
                "NotifyPointerMotionAbsolute",
                &(
                    &self.grant.session,
                    Options::new(),
                    self.node,
                    f64::from(left) + f64::from(x),
                    f64::from(top) + f64::from(y),
                ),
            )
            .map_err(|_| "input_unknown")
    }
    pub fn button(&self, button: i32, down: bool) -> Check<()> {
        self.press("NotifyPointerButton", button, down)
    }
    pub fn key(&self, symbol: i32, down: bool) -> Check<()> {
        self.press("NotifyKeyboardKeysym", symbol, down)
    }
    fn press(&self, method: &str, code: i32, down: bool) -> Check<()> {
        remote(&self.grant.bus)
            .map_err(|_| "portal")?
            .call(
                method,
                &(&self.grant.session, Options::new(), code, u32::from(down)),
            )
            .map_err(|_| "input_unknown")
    }
    pub fn scroll(&self, steps: i32) -> Check<()> {
        remote(&self.grant.bus)
            .map_err(|_| "portal")?
            .call(
                "NotifyPointerAxisDiscrete",
                &(&self.grant.session, Options::new(), 0u32, steps),
            )
            .map_err(|_| "input_unknown")
    }
}
