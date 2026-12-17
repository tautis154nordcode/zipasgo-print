#[cfg(unix)]
use std::os::unix::net::UnixDatagram;

/// Sends READY/STOPPING and similar states to systemd; a no-op outside systemd.
pub fn notify(message: &str) -> std::io::Result<()> {
    let Some(socket) = std::env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    #[cfg(unix)]
    {
        let socket = std::path::PathBuf::from(socket);
        let datagram = UnixDatagram::unbound()?;
        datagram.send_to(message.as_bytes(), socket)?;
    }
    #[cfg(not(unix))]
    let _ = (socket, message);
    Ok(())
}
