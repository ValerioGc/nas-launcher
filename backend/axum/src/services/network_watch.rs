//! Notices when the NAS loses its router or its way out to the internet, and when they come back.
//! Every two minutes the launcher reads the default routes and, with a router, opens a connection to
//! the forge the updates come from. Two failed rounds in a row make a warning, and the first good
//! round after it a notice with the start and the length of the outage. The routes and the error of
//! the round go into the log of the notification.

use crate::{
    apps::services::nas_system_settings::updates,
    services::{
        notifications::{self, Notice, Tone},
        packages::forge,
    },
    utils::{self, now_ms, Mode},
};
use sqlx::SqlitePool;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);
const MISSES: u32 = 2;
const SOURCE: &str = "nas-system-settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Online,
    /// A router answers on the local network, the internet does not.
    NoInternet,
    /// No default route through a router, as with no address from the DHCP server.
    NoRouter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Lost(Link),
    /// The network works again after an outage that was notified, down since that time in ms.
    Restored {
        since: i64,
    },
}

/// The failed rounds in a row, when the outage began and what was notified of it.
#[derive(Debug, Default)]
pub struct Watch {
    misses: u32,
    since: Option<i64>,
    notified: Option<Link>,
}

impl Watch {
    /// Takes the result of one round and says what to notify, if anything.
    pub fn observe(&mut self, link: Link, now: i64) -> Option<Event> {
        if link == Link::Online {
            let since = self.since.take();
            self.misses = 0;
            return self.notified.take().map(|_| Event::Restored {
                since: since.unwrap_or(now),
            });
        }
        self.since.get_or_insert(now);
        self.misses += 1;
        if self.misses < MISSES || self.notified == Some(link) {
            return None;
        }
        self.notified = Some(link);
        Some(Event::Lost(link))
    }
}

/// Whether one of the routing tables of `/proc/net` holds a default route through a router. A
/// default route without a gateway, such as the one of an IPv4 link-local address, does not count.
pub fn has_router(ipv4: &str, ipv6: &str) -> bool {
    const UP_AND_GATEWAY: u32 = 0x3;
    let v4 = ipv4.lines().skip(1).any(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        matches!(fields.as_slice(), [iface, "00000000", gateway, flags, ..]
            if *iface != "lo"
                && *gateway != "00000000"
                && u32::from_str_radix(flags, 16).is_ok_and(|flags| flags & UP_AND_GATEWAY == UP_AND_GATEWAY))
    });
    let zero = "0".repeat(32);
    let v6 = ipv6.lines().any(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        matches!(fields.as_slice(), [destination, "00", _, _, next_hop, .., iface]
            if *destination == zero && *next_hop != zero && *iface != "lo")
    });
    v4 || v6
}

/// Opens a connection to the forge and closes it at once, or says why it could not.
async fn reaches_forge() -> Result<(), String> {
    let (host, port) =
        forge::endpoint(updates::provider()).ok_or("the address of the forge cannot be read")?;
    let connect = tokio::net::TcpStream::connect((host.as_str(), port));
    match tokio::time::timeout(PROBE_TIMEOUT, connect).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(format!("{host}:{port} not reached: {error}")),
        Err(_) => Err(format!(
            "{host}:{port} not reached within {PROBE_TIMEOUT:?}"
        )),
    }
}

/// Whether the forge of the updates can be reached now.
pub async fn online() -> bool {
    reaches_forge().await.is_ok()
}

/// One round, with the details that explain it.
async fn probe() -> (Link, String) {
    let ipv4 = tokio::fs::read_to_string("/proc/net/route")
        .await
        .unwrap_or_default();
    let ipv6 = tokio::fs::read_to_string("/proc/net/ipv6_route")
        .await
        .unwrap_or_default();
    let routes = format!("IPv4 routes:\n{ipv4}\nIPv6 routes:\n{ipv6}");
    if !has_router(&ipv4, &ipv6) {
        return (
            Link::NoRouter,
            format!("No default route through a router.\n\n{routes}"),
        );
    }
    match reaches_forge().await {
        Ok(()) => (Link::Online, routes),
        Err(reason) => (Link::NoInternet, format!("{reason}\n\n{routes}")),
    }
}

pub fn notice_for(event: Event, now: i64) -> (Notice, Tone) {
    match event {
        Event::Lost(Link::NoRouter) => (
            Notice::new(
                "networkNoRouter",
                "Local network unavailable",
                "No address from the router, or no active network link. Other devices cannot reach the NAS until the network is back.",
            ),
            Tone::Warning,
        ),
        Event::Lost(_) => (
            Notice::new(
                "networkNoInternet",
                "No internet connection",
                "The local network works but the internet cannot be reached. Update checks and application downloads are unavailable.",
            ),
            Tone::Warning,
        ),
        Event::Restored { since } => {
            let minutes = ((now - since).max(0) + 59_999) / 60_000;
            (
                Notice::new(
                    "networkRestored",
                    "Network restored",
                    format!("Connection available again after an outage of {} min.", minutes.max(1)),
                )
                .with("downAt", since.to_string())
                .with("minutes", minutes.max(1).to_string()),
                Tone::Info,
            )
        }
    }
}

async fn report(db: &SqlitePool, event: Event, details: &str) {
    let (mut notice, tone) = notice_for(event, now_ms());
    if tone == Tone::Warning {
        notice = notice.detail("network", details, None).await;
    }
    notifications::record(db, SOURCE, tone, notice).await;
}

/// Checks the network every two minutes for as long as the launcher runs.
pub async fn run(db: SqlitePool) {
    if !utils::is_real(Mode::Network) {
        return;
    }
    let mut watch = Watch::default();
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let (link, details) = probe().await;
        if let Some(event) = watch.observe(link, now_ms()) {
            report(&db, event, &details).await;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/services/network_watch.rs"]
mod tests;
