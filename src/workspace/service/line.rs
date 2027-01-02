use super::*;
pub(super) fn read_line(socket: &UnixStream) -> Result<Vec<u8>> {
    limited(socket, 1024 * 1024)
}

pub(super) fn limited(socket: &UnixStream, bytes: u64) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(socket)
        .take(bytes)
        .read_until(b'\n', &mut line)
        .map_err(|_| LOST)?;
    if line.last() != Some(&b'\n') {
        return Err(LOST);
    }
    Ok(line)
}
