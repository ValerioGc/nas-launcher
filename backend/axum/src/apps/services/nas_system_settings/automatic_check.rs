//! The automatic check of the updates, when the NAS starts and at the chosen frequency.
//!
//! One round reads the components of the NAS, the Debian packages and the applications, and leaves
//! a single notification for everything there is to install. It never installs anything. The
//! applications are left out while the App Manager checks them on its own, which notifies them
//! already. A round waits for the forge to be reachable, so a NAS that starts before its router
//! does not lose it.
//!
//! While a mail application is installed a round goes every few hours whatever the settings, so
//! the mails, which follow the settings of that application, do not wait for someone to open the
//! updates.

use super::{
    system_updates::{self, Level, Package},
    updates::{self, NewReleases},
};
use crate::{
    apps::services::nas_app_manager::{self, Frequency},
    http::error::ApiFailure,
    services::{
        mail_events, manifest, network_watch,
        notifications::{self, Notice, Tone},
        packages::{self, Offer},
        session::Session,
        settings::{self, Section},
    },
    utils::{self, now_ms, Mode},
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AutomaticCheck {
    /// Once at every start of the NAS.
    pub on_start: bool,
    pub periodic: bool,
    /// How often the periodic check runs, counted from the last automatic one.
    pub frequency: Frequency,
}

impl Default for AutomaticCheck {
    fn default() -> Self {
        Self {
            on_start: false,
            periodic: false,
            frequency: Frequency::Daily,
        }
    }
}

impl AutomaticCheck {
    fn enabled(self) -> bool {
        self.on_start || self.periodic
    }

    /// Whether a round is due, with `starting` until the first one after the start of the NAS. A
    /// last round in the future comes from a clock set back and does not hold the next one.
    pub fn due(self, starting: bool, last: Option<i64>, now: i64) -> bool {
        let period = i64::try_from(self.frequency.period().as_millis()).unwrap_or(i64::MAX);
        (self.on_start && starting)
            || (self.periodic && last.is_none_or(|at| at > now || now - at >= period))
    }
}

/// The saved settings. Until they are chosen the check is on only while a mail application is
/// installed, which has always come with one.
pub async fn load(db: &SqlitePool) -> Result<AutomaticCheck, ApiFailure> {
    if let Some(saved) = settings::read(db, Section::AutomaticCheck).await? {
        return Ok(saved);
    }
    let mail = mail_installed().await;
    Ok(AutomaticCheck {
        on_start: mail,
        periodic: mail,
        ..AutomaticCheck::default()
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

/// What one round read. A source without an answer, or left out, is `None`.
#[derive(Debug, Default)]
pub struct Found {
    pub nas: Option<NewReleases>,
    pub system: Option<Vec<Package>>,
    pub apps: Option<Vec<Offer>>,
}

/// The releases each source had at its last answer, so that a version is announced once.
#[derive(Debug, Default)]
pub struct Seen {
    nas: BTreeSet<String>,
    system: BTreeSet<String>,
    apps: BTreeSet<String>,
    notified: BTreeSet<String>,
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

    fn take_apps(&mut self, found: Option<&[Offer]>) -> bool {
        Self::take(&mut self.apps, found.map(nas_app_manager::newer_releases))
    }

    /// Whether something is waiting that no notification has told yet.
    fn take_untold(&mut self) -> bool {
        let named = |source: &str, ids: &BTreeSet<String>| {
            ids.iter()
                .map(|id| format!("{source}:{id}"))
                .collect::<Vec<_>>()
        };
        let all: BTreeSet<String> = [
            named("nas", &self.nas),
            named("system", &self.system),
            named("apps", &self.apps),
        ]
        .concat()
        .into_iter()
        .collect();
        Self::take(&mut self.notified, Some(all))
    }
}

/// The one notification of everything there is to install, none when there is nothing. `areas`
/// says where the updates are, for the interface to translate.
pub fn notice(found: &Found) -> Option<Notice> {
    let nas = found.nas.as_ref().map_or(0, |found| found.len());
    let system = found.system.as_deref().unwrap_or_default();
    let apps = found
        .apps
        .iter()
        .flatten()
        .filter(|offer| offer.update_available)
        .count();
    let count = nas + system.len() + apps;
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
        (apps > 0, "apps"),
    ]
    .into_iter()
    .filter_map(|(present, area)| present.then_some(area))
    .collect::<Vec<_>>()
    .join(",");
    Some(
        Notice::new(
            "updatesAvailable",
            format!("Updates to install ({count})"),
            "Updates can be installed from Settings > Updates and, for the applications, from the Application manager.",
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

/// Keeps the answer of a source, or says in the journal why there is none.
fn answer<T>(source: &str, found: Result<T, ApiFailure>) -> Option<T> {
    found
        .inspect_err(|failure| {
            eprintln!("automatic check of the {source} failed: {}", failure.1);
        })
        .ok()
}

/// Reads every source. The applications only when their updates are to be notified here.
async fn read(db: &SqlitePool, session: &Session, with_apps: bool) -> Found {
    let mut found = Found::default();
    if utils::is_real(Mode::Packages) {
        found.nas = answer("NAS components", updates::find().await);
        if let Some(newer) = &found.nas {
            updates::keep(db, session, newer).await;
        }
        if with_apps {
            found.apps = answer("applications", packages::check(db, false).await);
        }
    }
    if utils::is_real(Mode::Apt) {
        refresh_index(db).await;
        found.system = answer("system packages", system_updates::upgradable().await);
    }
    found
}

/// One round, which mails what is new and, when the check is on, leaves the notification.
async fn round(db: &SqlitePool, session: &Session, wanted: AutomaticCheck, seen: &mut Seen) {
    let with_apps = wanted.enabled()
        && !nas_app_manager::load_settings(db)
            .await
            .unwrap_or_default()
            .auto_check;
    let found = read(db, session, with_apps).await;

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
    let apps = found.apps.as_deref();
    if seen.take_apps(apps) {
        if let Some(notice) = packages::updates_notice(apps.unwrap_or_default()) {
            mail_events::forward(&notice);
        }
    }

    if wanted.enabled() && seen.take_untold() {
        if let Some(notice) = notice(&found) {
            notifications::announce(db, "nas-system-settings", Tone::Info, notice).await;
        }
    }
}

/// Runs the checks for as long as the launcher does.
pub async fn watch(db: SqlitePool, session: Session) {
    if !utils::is_real(Mode::Packages) && !utils::is_real(Mode::Apt) {
        return;
    }
    let mut seen = Seen::default();
    let mut starting = true;
    let mut last: Option<Instant> = None;
    loop {
        let wanted = load(&db).await.unwrap_or_default();
        let checked = updates::checks(&db).await.automatic;
        let due = wanted.due(starting, checked, now_ms())
            || (last.is_none_or(|at| at.elapsed() >= MAIL_EVERY) && mail_installed().await);
        if !due {
            // Turning the check at the start on later waits for the next start.
            starting = false;
        } else if network_watch::online().await {
            starting = false;
            last = Some(Instant::now());
            round(&db, &session, wanted, &mut seen).await;
            updates::record_check(&db, |checks| &mut checks.automatic).await;
        }
        tokio::time::sleep(TICK).await;
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/nas_system_settings/automatic_check.rs"]
mod tests;
