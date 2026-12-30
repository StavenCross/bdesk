//! The passive probe never requests input. Window operations use the personal service.
use serde_json::{Value, json};
use std::{process::Command, time::Duration};
use zbus::blocking::{Proxy, connection::Builder};

type Result<T> = std::result::Result<T, (&'static str, &'static str)>;
const SESSION: (&str, &str) = ("unavailable", "session_unavailable");
const DISPLAY: (&str, &str) = ("unavailable", "primary_display_unavailable");
const PORTAL: (&str, &str) = ("unavailable", "portal_unavailable");

fn primary(data: &Value) -> Result<Value> {
    let mut active = data["outputs"]
        .as_array()
        .ok_or(DISPLAY)?
        .iter()
        .filter(|x| x["enabled"] == true && x["priority"] == 1);
    let one = active.next().ok_or(DISPLAY)?;
    if active.next().is_some() {
        return Err(DISPLAY);
    }
    let width = one["size"]["width"]
        .as_u64()
        .filter(|x| *x > 0)
        .ok_or(DISPLAY)?;
    let height = one["size"]["height"]
        .as_u64()
        .filter(|x| *x > 0)
        .ok_or(DISPLAY)?;
    let scale = one["scale"].as_f64().filter(|x| *x > 0.).ok_or(DISPLAY)?;
    Ok(json!({"width":width,"height":height,"scale":scale}))
}
pub fn probe() -> Result<Value> {
    let bus = Builder::session()
        .map_err(|_| SESSION)?
        .method_timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| SESSION)?;
    let portal = |interface| {
        Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            interface,
        )
        .map_err(|_| PORTAL)
    };
    let remote = portal("org.freedesktop.portal.RemoteDesktop")?;
    let cast = portal("org.freedesktop.portal.ScreenCast")?;
    let types: u32 = remote
        .get_property("AvailableDeviceTypes")
        .map_err(|_| PORTAL)?;
    let sources: u32 = cast
        .get_property("AvailableSourceTypes")
        .map_err(|_| PORTAL)?;
    let output = Command::new("/usr/bin/timeout")
        .args(["5", "/usr/bin/kscreen-doctor", "-j"])
        .output()
        .map_err(|_| DISPLAY)?;
    if !output.status.success() {
        return Err(DISPLAY);
    }
    let display = primary(&serde_json::from_slice(&output.stdout).map_err(|_| DISPLAY)?)?;
    Ok(
        json!({"primary":display,"advertised":{"keyboard":types&1!=0,"pointer":types&2!=0,"monitor":sources&1!=0},"control":"unverified"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_ignores_order_and_rejects_ambiguity() {
        let mut data = json!({"outputs":[{"enabled":true,"priority":2},{"enabled":true,"priority":1,"size":{"width":800,"height":600},"scale":1.25}]});
        assert_eq!(primary(&data).unwrap()["scale"], 1.25);
        data["outputs"][0]["priority"] = json!(1);
        assert_eq!(primary(&data), Err(DISPLAY));
        data["outputs"][0]["enabled"] = json!(false);
        data["outputs"][1]["enabled"] = json!(false);
        assert_eq!(primary(&data), Err(DISPLAY));
    }
}

pub(crate) mod window;
