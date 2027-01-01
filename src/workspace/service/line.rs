use super::*;
pub(super) fn read_line(socket: &UnixStream) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(socket)
        .take(1024 * 1024)
        .read_until(b'\n', &mut line)
        .map_err(|_| LOST)?;
    if line.last() != Some(&b'\n') {
        return Err(LOST);
    }
    Ok(line)
}
