//! The automatic check of the updates, when the NAS starts.
//!
//! One round reads the components and the Debian packages and leaves a single notification, without
//! installing anything. The App Manager checks the applications on its own. With a mail application
//! installed a round also runs every few hours, only for the mails of that application.

use super::{
    system_updates::{self, Level, Package},
    updates::{self, NewReleases},
};
use crate::{
    http::error::ApiFailure,
    services::{
        mail_events, manifest, network_watch,
        notifications::{self, Notice, Tone},
        session::Session,
        settings::{self, Section},
    },
    utils::{self, Mode},
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_secs(60);
const MAIL_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const REFRESH_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The package index is asked again after a failure, such as a mirror that does not answer.
const REFRESH_TRIES: u32 = 3;
const REFRESH_AGAIN: Duration = Duration::from_secs(5 * 60);

/// When the NAS looks for updates on its own.
/// Unknown fields are accepted, since earlier versions saved and exported a periodic check here.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomaticCheck {
    /// Once at every start of the NAS.
    pub on_start: bool,
}

/// Until the settings are saved, the check is on only while a mail application is installed.
pub async fn load(db: &SqlitePool) -> Result<AutomaticCheck, ApiFailure> {
    if let Some(saved) = settings::read(db, Section::AutomaticCheck).await? {
        return Ok(saved);
    }
    Ok(AutomaticCheck {
        on_start: mail_installed().await,
    })
}

pub async fn save(db: &SqlitePool, input: AutomaticCheck) -> Result<AutomaticCheck, ApiFailure> {
    settings::write(db, Section::AutomaticCheck, &input).await?;
    settings::record_saved(db, Section::AutomaticCheck).await;
    Ok(input)
}

async fn mail_installed() -> bool {
    mail_events::receiver(&manifest::all().await).is_some()
}

/// What one round read. A source without an answer is `None`.
#[derive(Debug, Default)]
pub struct Found {
    pub nas: Option<NewReleases>,
    pub system: Option<Vec<Package>>,
}

/// The releases each source had at its last answer, so that a version is mailed once.
#[derive(Debug, Default)]
pub struct Seen {
    nas: BTreeSet<String>,
    system: BTreeSet<String>,
}

impl Seen {
    /// Takes the releases of a source and says whether some are new. No answer changes nothing.
    fn take(known: &mut BTreeSet<String>, found: Option<BTreeSet<String>>) -> bool {
        let Some(found) = found else {
            return false;
        };
        let fresh = !found.is_subset(known);
        *known = found;
        fresh
    }

    fn take_nas(&mut self, found: Option<&NewReleases>) -> bool {
        let ids = found.map(|found| {
            found
                .iter()
                .map(|(component, (version, _))| format!("{}@{version}", component.id()))
                .collect()
        });
        Self::take(&mut self.nas, ids)
    }

    fn take_system(&mut self, found: Option<&[Package]>) -> bool {
        let ids = found.map(|packages| {
            packages
                .iter()
                .map(|package| format!("{}@{}", package.id, package.version))
                .collect()
        });
        Self::take(&mut self.system, ids)
    }
}

/// `areas` says where the updates are, for the interface to translate.
pub fn notice(found: &Found) -> Option<Notice> {
    let nas = found.nas.as_ref().map_or(0, |found| found.len());
    let system = found.system.as_deref().unwrap_or_default();
    let count = nas + system.len();
    if count == 0 {
        return None;
    }
    let security = system
        .iter()
        .filter(|package| package.level == Level::Security)
        .count();
    let areas = [
        (nas > 0, "nas"),
        (!system.is_empty() && security == 0, "system"),
        (security > 0, "systemSecurity"),
    ]
    .into_iter()
    .filter_map(|(present, area)| present.then_some(area))
    .collect::<Vec<_>>()
    .join(",");
    Some(
        Notice::new(
            "updatesAvailable",
            format!("Updates to install ({count})"),
            "Updates can be installed from Settings > Updates.",
        )
        .with("count", count.to_string())
        .with("security", security.to_string())
        .with("areas", areas),
    )
}

async fn refresh_index(db: &SqlitePool) {
    for attempt in 1..=REFRESH_TRIES {
        let refreshed =
            utils::systemctl(&["start", "nas-os-apt@refresh.service"], REFRESH_TIMEOUT).await;
        let Err(reason) = refreshed else {
            updates::record_check(db, |checks| &mut checks.packages).await;
            return;
        };
        eprintln!("the package index was not refreshed: {reason}");
        if attempt < REFRESH_TRIES {
            tokio::time::sleep(REFRESH_AGAIN).await;
        }
    }
}

fn answer<T>(source: &str, found: Result<T, ApiFailure>) -> Option<T> {
    found
        .inspect_err(|failure| {
            eprintln!("automatic check of the {source} failed: {}", failure.1);
        })
        .ok()
}

async fn read(db: &SqlitePool, session: &Session) -> Found {
    let mut found = Found::default();
    if utils::is_real(Mode::Packages) {
        found.nas = answer("NAS components", updates::find().await);
        if let Some(newer) = &found.nas {
            updates::keep(db, session, newer).await;
        }
    }
    if utils::is_real(Mode::Apt) {
        refresh_index(db).await;
        found.system = answer("system packages", system_updates::upgradable().await);
    }
    found
}

/// `told` is off for a round that only sends the mails.
async fn round(db: &SqlitePool, session: &Session, told: bool, seen: &mut Seen) {
    let found = read(db, session).await;

    // The mails of the components are sent as their releases are kept.
    seen.take_nas(found.nas.as_ref());
    let system = found.system.as_deref();
    if seen.take_system(system) {
        let packages = system.unwrap_or_default();
        mail_events::forward(
            &mail_events::upgrades_notice(packages)
                .with("packages", mail_events::upgrades_list(packages)),
        );
    }

    if told {
        if let Some(notice) = notice(&found) {
            notifications::announce(db, "nas-system-settings", Tone::Info, notice).await;
        }
    }
}

pub async fn watch(db: SqlitePool, session: Session) {
    if !utils::is_real(Mode::Packages) && !utils::is_real(Mode::Apt) {
        return;
    }
    let mut seen = Seen::default();
    let mut starting = true;
    let mut last: Option<Instant> = None;
    loop {
        let at_start = starting && load(&db).await.unwrap_or_default().on_start;
        let due = at_start
            || (last.is_none_or(|at| at.elapsed() >= MAIL_EVERY) && mail_installed().await);
        if !due {
            // Turning the check at the start on later waits for the next start.
            starting = false;
        } else if network_watch::online().await {
            starting = false;
            last = Some(Instant::now());
            round(&db, &session, at_start, &mut seen).await;
            updates::record_check(&db, |checks| &mut checks.automatic).await;
        }
        tokio::time::sleep(TICK).await;
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/nas_system_settings/automatic_check.rs"]
mod tests;
