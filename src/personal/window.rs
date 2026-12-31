use super::*;
#[test]
fn confinement_requires_whole_visible_window_on_current_output() {
    let display = json!({"name":"primary","pos":{"x":-100,"y":5},"size":{"width":800,"height":600},"scale":1.0,"rotation":1});
    assert!(contains(&display, [-100., 5., 800., 600.]));
    assert!(!contains(&display, [-101., 5., 800., 600.]));
    assert!(!contains(&display, [0., 6., 700., 600.]));
    assert!(!contains(&display, [0., 5., 0., 20.]));
    assert!(!contains(&display, [0., 5., f64::NAN, 20.]));
    assert!(!contains(&Value::Null, [0., 5., 200., 20.]));
}
use std::collections::HashMap;
use zbus::{blocking::Connection, zvariant::OwnedValue};
type Props = HashMap<String, OwnedValue>;
type Hit = (String, String, String, i32, f64, Props);
type Check<T> = std::result::Result<T, &'static str>;
fn contains(display: &Value, [x, y, w, h]: [f64; 4]) -> bool {
    let (Some(l), Some(t), Some(width), Some(height)) = (
        display["pos"]["x"].as_f64(),
        display["pos"]["y"].as_f64(),
        display["size"]["width"].as_f64(),
        display["size"]["height"].as_f64(),
    ) else {
        return false;
    };
    display["scale"] == 1.0
        && display["rotation"] == 1
        && w > 0.
        && h > 0.
        && x >= l
        && y >= t
        && x + w <= l + width
        && y + h <= t + height
}
pub(crate) struct Seat {
    bus: Connection,
    layout: Value,
    compositor: String,
    stamp: Option<(u64, i64, i64)>,
}
// KWin can save a primary-only change without a wl_output event. A rewrite
// invalidates a snapshot, but never establishes which display is safe.
fn output_stamp() -> Option<(u64, i64, i64)> {
    use std::{env, os::unix::fs::MetadataExt, path::PathBuf};
    let dir = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let data = std::fs::symlink_metadata(dir.join("kwinoutputconfig.json")).ok()?;
    Some((data.ino(), data.mtime(), data.mtime_nsec()))
}
fn layout() -> Check<Value> {
    let raw = Command::new("/usr/bin/timeout")
        .args(["3", "/usr/bin/kscreen-doctor", "-j"])
        .output()
        .map_err(|_| "screen")?;
    if !raw.status.success() {
        return Err("screen");
    }
    let state: Value = serde_json::from_slice(&raw.stdout).map_err(|_| "layout")?;
    primary(&state).map_err(|_| "primary")?;
    let mut outputs = vec![];
    for output in state["outputs"]
        .as_array()
        .ok_or("output")?
        .iter()
        .filter(|v| v["enabled"] == true)
    {
        let mut d = json!({});
        for key in ["name", "pos", "size", "scale", "rotation", "priority", "id"] {
            d[key] = output[key].clone();
        }
        outputs.push(d);
    }
    outputs.sort_by_key(|o| o["priority"].as_i64());
    Ok(json!(outputs))
}
fn compositor(bus: &Connection) -> Check<String> {
    Proxy::new(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .map_err(|_| "kwin")?
    .call("GetNameOwner", &("org.kde.KWin",))
    .map_err(|_| "kwin")
}
impl Seat {
    pub fn connect(bus: Connection) -> Check<Self> {
        let seat = Self {
            stamp: output_stamp(),
            compositor: compositor(&bus)?,
            bus,
            layout: layout()?,
        };
        seat.check()?;
        // Reject known window confinement failures before granting a checkout.
        primary_monitor(&seat.layout)?;
        Ok(seat)
    }
    pub fn name(&self) -> Option<String> {
        self.layout[0]["name"].as_str().map(str::to_owned)
    }
    pub fn primary_active(&self) -> Check<()> {
        let active: String = Proxy::new(&self.bus, "org.kde.KWin", "/KWin", "org.kde.KWin")
            .map_err(|_| "kwin")?
            .call("activeOutputName", &())
            .map_err(|_| "active_output")?;
        if self.layout[0]["name"] != active {
            return Err("primary_changed");
        }
        Ok(())
    }
    pub fn check(&self) -> Check<()> {
        self.primary_active()?;
        if compositor(&self.bus)? != self.compositor
            || layout()? != self.layout
            || output_stamp() != self.stamp
            || self.layout[0]["priority"] != 1
        {
            return Err("primary_changed");
        }
        let locked: bool = Proxy::new(
            &self.bus,
            "org.freedesktop.ScreenSaver",
            "/ScreenSaver",
            "org.freedesktop.ScreenSaver",
        )
        .map_err(|_| "lock")?
        .call("GetActive", &())
        .map_err(|_| "lock")?;
        if locked {
            return Err("locked");
        }
        Ok(())
    }
    fn runner(&self) -> Check<Proxy<'_>> {
        Proxy::new(
            &self.bus,
            "org.kde.KWin",
            "/WindowsRunner",
            "org.kde.krunner1",
        )
        .map_err(|_| "runner")
    }
    fn matches(&self, marker: &str) -> Check<Vec<Hit>> {
        self.runner()?
            .call("Match", &(marker,))
            .map_err(|_| "match")
    }
    pub fn window(&self, pid: u32, marker: &str) -> Check<String> {
        let hits = self.matches(marker)?;
        let mut targets = hits.iter().filter(|h| h.1.starts_with(marker));
        let id = targets
            .next()
            .and_then(|h| h.0.strip_prefix("0_"))
            .ok_or("no_window")?;
        if targets.next().is_some() {
            return Err("ambiguous");
        }
        let (owner, caption) = self.details(id)?;
        if owner != pid || !caption.starts_with(marker) {
            return Err("unsafe_window");
        }
        self.check()?;
        Ok(id.to_string())
    }
}

impl Seat {
    // KScreen sizes are physical while the combined input stream is logical.
    pub fn extent(&self) -> Check<(i32, i32)> {
        let mut size = (0, 0);
        for out in self.layout.as_array().ok_or("layout")? {
            let scale = out["scale"].as_f64().filter(|s| *s > 0.).ok_or("layout")?;
            if out["rotation"] != 1 {
                return Err("unsupported_layout");
            }
            let edge = |axis: &str, len: &str| {
                let offset = out["pos"][axis]
                    .as_i64()
                    .filter(|n| *n >= 0)
                    .ok_or("layout")?;
                let length = out["size"][len].as_f64().ok_or("layout")?;
                Ok::<i32, &str>((offset as f64 + length / scale).round() as i32)
            };
            size.0 = size.0.max(edge("x", "width")?);
            size.1 = size.1.max(edge("y", "height")?);
        }
        Ok(size)
    }
    pub fn monitor(&self) -> Check<bdesk::portal::Monitor> {
        self.check()?;
        let primary = &self.layout[0];
        let output = Command::new("/usr/bin/timeout")
            .args(["3", "/usr/bin/kscreen-doctor", "--dpms", "show"])
            .env("LC_ALL", "C")
            .output()
            .map_err(|_| "display_power_unknown")?;
        if !output.status.success() {
            return Err("display_power_unknown");
        }
        power(
            &String::from_utf8_lossy(&output.stdout),
            primary["name"].as_str().ok_or("primary")?,
        )?;
        primary_monitor(&self.layout)
    }
}

mod discovery;
mod marker;
fn primary_monitor(layout: &Value) -> Check<bdesk::portal::Monitor> {
    let primary = &layout[0];
    if primary["scale"] != 1.0 || primary["rotation"] != 1 {
        return Err("unsupported_layout");
    }
    let coord = |v: &Value| {
        v.as_i64()
            .and_then(|i| i32::try_from(i).ok())
            .ok_or("geometry")
    };
    let size = (
        coord(&primary["size"]["width"])?,
        coord(&primary["size"]["height"])?,
    );
    let position = (coord(&primary["pos"]["x"])?, coord(&primary["pos"]["y"])?);
    if layout
        .as_array()
        .ok_or("geometry")?
        .iter()
        .skip(1)
        .any(|d| d["pos"] == primary["pos"])
    {
        return Err("mirrored_primary");
    }
    Ok(bdesk::portal::Monitor { size, position })
}

#[test]
fn power_must_match_primary_exactly() {
    let state = "dpms mode for screen DP-10: on\ndpms mode for screen DP-1: off\n";
    assert_eq!(power(state, "DP-10"), Ok(()));
    assert_eq!(power(state, "DP-1"), Err("display_asleep"));
    assert!(power(state, "DP-2").is_err());
    assert!(power(&state.repeat(2), "DP-10").is_err());
}

fn power(state: &str, name: &str) -> Check<()> {
    let prefix = format!("dpms mode for screen {name}: ");
    let mut modes = state.lines().filter_map(|line| line.strip_prefix(&prefix));
    match (modes.next(), modes.next()) {
        (Some("on"), None) => Ok(()),
        (Some("off"), None) => Err("display_asleep"),
        _ => Err("display_power_unknown"),
    }
}

#[test]
fn checkout_requires_supported_primary_only() {
    let mut layout = json!([
        {"pos":{"x":-800,"y":0},"size":{"width":800,"height":600},"rotation":1,"scale":1},
        {"pos":{"x":0,"y":0},"scale":1.5,"rotation":2}
    ]);
    assert!(primary_monitor(&layout).is_ok());
    layout[0]["rotation"] = json!(2);
    assert!(matches!(
        primary_monitor(&layout),
        Err("unsupported_layout")
    ));
    layout[0]["rotation"] = json!(1);
    layout[1]["pos"] = layout[0]["pos"].clone();
    assert!(matches!(primary_monitor(&layout), Err("mirrored_primary")));
    layout[0]["pos"]["x"] = Value::Null;
    assert!(matches!(primary_monitor(&layout), Err("geometry")));
}
