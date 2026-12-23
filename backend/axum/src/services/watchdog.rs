//! The watchdog of systemd. With `WatchdogSec=` set on the unit, systemd passes `WATCHDOG_USEC` and
//! restarts the launcher when it stops saying it is alive. The launcher says so only after one of
//! its own requests has been answered, so a blocked server is restarted while a busy one is not.

use std::{
    io,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixDatagram},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// The first bytes of an HTTP answer, whatever its status.
const ANSWER: &[u8] = b"HTTP/1.";

/// How long an HTTP server at `address` took to answer `GET /health`, or none when it did not.
/// Any status counts, since what matters is that the server answers at all.
pub async fn answers(address: &str, timeout: Duration) -> Option<Duration> {
    let started = Instant::now();
    let probe = async {
        let mut stream = TcpStream::connect(address).await.ok()?;
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .ok()?;
        let mut head = [0u8; 7];
        stream.read_exact(&mut head).await.ok()?;
        (head == ANSWER).then(|| started.elapsed())
    };
    tokio::time::timeout(timeout, probe).await.ok().flatten()
}

/// How often to say the launcher is alive, a third of the time systemd allows, when it watches.
pub fn interval(usec: Option<&str>) -> Option<Duration> {
    let usec: u64 = usec?.trim().parse().ok().filter(|usec| *usec > 0)?;
    Some(Duration::from_micros(usec / 3))
}

/// Whether systemd watches the launcher that runs now.
pub fn applied() -> bool {
    interval(std::env::var("WATCHDOG_USEC").ok().as_deref()).is_some()
}

/// Sends one message to the notification socket of systemd, abstract when it starts with `@`.
pub async fn notify(socket: &str, message: &str) -> io::Result<()> {
    let (socket, message) = (socket.to_owned(), message.to_owned());
    tokio::task::spawn_blocking(move || {
        let address = match socket.strip_prefix('@') {
            Some(name) => SocketAddr::from_abstract_name(name.as_bytes())?,
            None => SocketAddr::from_pathname(&socket)?,
        };
        UnixDatagram::unbound()?
            .send_to_addr(message.as_bytes(), &address)
            .map(drop)
    })
    .await
    .map_err(io::Error::other)?
}

/// Says the launcher listening on `port` is alive for as long as it answers. Does nothing when
/// systemd does not watch it.
pub async fn keep(port: u16) {
    let Some(every) = interval(std::env::var("WATCHDOG_USEC").ok().as_deref()) else {
        return;
    };
    let Some(socket) = std::env::var("NOTIFY_SOCKET").ok() else {
        return;
    };
    let address = format!("127.0.0.1:{port}");
    loop {
        tokio::time::sleep(every).await;
        if answers(&address, PROBE_TIMEOUT.min(every)).await.is_some() {
            if let Err(error) = notify(&socket, "WATCHDOG=1").await {
                eprintln!("systemd was not told the launcher is alive: {error}");
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/services/watchdog.rs"]
mod tests;
