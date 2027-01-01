use super::*;
pub(in crate::workspace) fn operator_request(stream: &mut UnixStream, seat: &Seat) -> Result<()> {
    secure(stream)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(150)))
        .map_err(|_| IO)?;
    let r: Request = serde_json::from_slice(&read_line(stream)?).map_err(|_| BAD)?;
    // Status and emergency stop must remain usable even during rollback.
    let result = match r.op.as_str() {
        "status" | "stop" => seat.operator(&r.op),
        op if op == endpoint("play") => seat.operator("play"),
        op if op == endpoint("handback") => seat.operator("handback"),
        _ => Err(MISMATCH),
    };
    let response = crate::reply(result.map(|mut data| {
        data["service_revision"] = json!(bdesk::package::service_revision());
        data
    }));
    writeln!(stream, "{response}").map_err(|_| LOST)
}
