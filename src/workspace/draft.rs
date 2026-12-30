//! Keep the live editor binding. Applications own persistence and conflict resolution.
use super::Result;
use bdesk::checkout::Session;
use std::path::PathBuf;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::OwnedValue,
};

const WINDOW: &str = "/kwrite/MainWindow_1";
const WIDGET: &str = "org.qtproject.Qt.QWidget";
const LOST: (&str, &str) = ("refused", "window_changed");

#[derive(PartialEq)]
pub enum WindowId {
    Private(u32),
    Personal(String),
}

pub struct Draft {
    pub directed: bool,
    pub pid: u32,
    pub application: Option<bdesk::accessibility::Application>,
    pub recovered: bool,
    pub file: PathBuf,
    pub owner: Session,
    pub peer: Option<String>,
    pub editor_id: Option<(String, String)>,
    pub window_id: Option<WindowId>,
}
impl Draft {
    // Reserve space for the editor's trailing newline on every input route.
    pub fn check_insertion(previous: &str, body: &str) -> Result<()> {
        if body.is_empty() || previous.len() + body.len() > 65536 || body.contains('\0') {
            return Err(("refused", "invalid_text"));
        }
        Ok(())
    }

    pub fn private_window(&self) -> Option<u32> {
        match self.window_id {
            Some(WindowId::Private(id)) => Some(id),
            _ => None,
        }
    }
    pub fn bind(&mut self, bus: &Connection) -> Result<()> {
        let dbus = Proxy::new(
            bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .map_err(|_| LOST)?;
        let peer: String = dbus
            .call("GetNameOwner", &(format!("org.kde.kwrite-{}", self.pid),))
            .map_err(|_| LOST)?;
        let actual: u32 = dbus
            .call("GetConnectionUnixProcessID", &(&peer,))
            .map_err(|_| LOST)?;
        if actual != self.pid {
            return Err(LOST);
        }
        self.peer = Some(peer);
        self.window(bus)
    }
    fn property(&self, bus: &Connection, name: &str) -> Result<OwnedValue> {
        let peer = self.peer.as_deref().ok_or(("refused", "document_closed"))?;
        Proxy::new(bus, peer, WINDOW, "org.freedesktop.DBus.Properties")
            .map_err(|_| LOST)?
            .call("Get", &(WIDGET, name))
            .map_err(|_| LOST)
    }
    pub fn document(&self, bus: &Connection) -> Result<()> {
        let path = String::try_from(self.property(bus, "windowFilePath")?).map_err(|_| LOST)?;
        if std::path::Path::new(&path) != self.file {
            return Err(("refused", "document_changed"));
        }
        Ok(())
    }
    pub fn window(&self, bus: &Connection) -> Result<()> {
        self.document(bus)?;
        if !bool::try_from(self.property(bus, "isActiveWindow")?).map_err(|_| LOST)? {
            return Err(("refused", "focus_changed"));
        }
        Ok(())
    }
    pub fn clean(&self, bus: &Connection) -> Result<()> {
        self.window(bus)?;
        if bool::try_from(self.property(bus, "windowModified")?).map_err(|_| LOST)? {
            return Err(("refused", "unsaved_changes"));
        }
        Ok(())
    }
    // Stop can arrive during the window checks. Admit the effect only after
    // the last read, and keep it in flight until the editor exits.
    pub fn close(
        &self,
        bus: &Connection,
        admit: impl FnOnce() -> Result<super::seat::Flight>,
    ) -> Result<super::seat::Flight> {
        let widget =
            Proxy::new(bus, self.peer.as_deref().ok_or(LOST)?, WINDOW, WIDGET).map_err(|_| LOST)?;
        self.clean(bus)?;
        let flight = admit()?;
        let closed: bool = widget
            .call("close", &())
            .map_err(|_| ("unknown", "close_unverified"))?;
        if !closed {
            return Err(("unknown", "close_declined"));
        }
        Ok(flight)
    }
}
