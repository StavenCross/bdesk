//! Build the selected session environment only after validating the checkout.
use super::*;
impl Server {
    pub(super) fn plugin_environment(&self) -> Result<Value> {
        match &self.desktop.as_ref().ok_or(IO)?.backend {
            Backend::Private(ws) => Ok(
                json!({"BDESK_DESKTOP":"agent","DISPLAY":ws.display,"DBUS_SESSION_BUS_ADDRESS":ws.bus,"XAUTHORITY":ws.dir.path().join("Xauthority")}),
            ),
            Backend::Personal { .. } => {
                let mut context = json!({"BDESK_DESKTOP":"human"});
                for key in [
                    "DISPLAY",
                    "WAYLAND_DISPLAY",
                    "DBUS_SESSION_BUS_ADDRESS",
                    "XAUTHORITY",
                ] {
                    if let Ok(value) = env::var(key) {
                        context[key] = json!(value);
                    }
                }
                Ok(context)
            }
        }
    }
}
