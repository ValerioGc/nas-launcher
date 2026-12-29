//! Gives the storage group what is already on the data disks, once per disk. New files inherit the
//! group from the user's folder. The walk runs as root in its own unit, so it never delays the
//! mounts.

use super::{output, owner, GROUP, VOLUMES_ROOT};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{fchown, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

const UNIT: &str = "nas-os-storage-access.service";
const SETGID: u32 = 0o2000;
/// O_NONBLOCK, O_DIRECTORY and O_NOFOLLOW on x86-64 Linux.
const NONBLOCK: i32 = 0x800;
const DIRECTORY: i32 = 0x10000;
const NOFOLLOW: i32 = 0x20000;

#[derive(Debug, Default, PartialEq, Eq)]
struct Outcome {
    changed: u64,
    failed: u64,
}

/// Beside the user's folder, where only root can write. It holds the group the disk was given to, so
/// a disk of another NAS is walked again.
fn marker(home: &Path) -> Option<PathBuf> {
    let user = home.file_name()?.to_str()?;
    Some(home.with_file_name(format!(".access-{user}")))
}

/// The user's folders whose content was not walked yet. Without the setgid bit the folder is not
/// ready, or its filesystem keeps no permissions.
fn pending(volumes: &Path, user: &str, gid: u32) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(volumes) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path().join(".nas-users").join(user))
        .filter(|home| {
            fs::symlink_metadata(home).is_ok_and(|metadata| {
                metadata.is_dir() && metadata.gid() == gid && metadata.mode() & SETGID != 0
            })
        })
        .filter(|home| {
            marker(home)
                .and_then(|path| fs::read_to_string(path).ok())
                .and_then(|text| text.trim().parse::<u32>().ok())
                != Some(gid)
        })
        .collect()
}

/// The mode an entry needs, `None` when it already has the group.
fn shared_mode(directory: bool, mode: u32, same_group: bool) -> Option<u32> {
    let mode = mode & 0o7777;
    if directory {
        let owner = if same_group { 0 } else { (mode & 0o700) >> 3 };
        let wanted = mode | SETGID | owner;
        (!same_group || wanted != mode).then_some(wanted)
    } else {
        (!same_group).then_some(mode & 0o777 | (mode & 0o600) >> 3)
    }
}

/// Through the descriptor of the parent, so a link put in place meanwhile is never followed.
fn below(directory: &File, name: &std::ffi::OsStr) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd())).join(name)
}

fn open(path: &Path, flags: i32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(flags | NOFOLLOW | NONBLOCK)
        .open(path)
}

fn share(entry: &File, gid: u32, outcome: &mut Outcome) -> io::Result<()> {
    let metadata = entry.metadata()?;
    let same_group = metadata.gid() == gid;
    let Some(mode) = shared_mode(metadata.is_dir(), metadata.mode(), same_group) else {
        return Ok(());
    };
    if !same_group {
        fchown(entry, None, Some(gid))?;
    }
    entry.set_permissions(fs::Permissions::from_mode(mode))?;
    outcome.changed += 1;
    Ok(())
}

fn walk(directory: &File, device: u64, gid: u32, outcome: &mut Outcome) -> io::Result<()> {
    // Before its content is read, so what is created meanwhile inherits the group.
    share(directory, gid, outcome)?;
    for entry in fs::read_dir(below(directory, "".as_ref()))? {
        if visit(directory, entry?, device, gid, outcome).is_err() {
            outcome.failed += 1;
        }
    }
    Ok(())
}

fn visit(
    parent: &File,
    entry: fs::DirEntry,
    device: u64,
    gid: u32,
    outcome: &mut Outcome,
) -> io::Result<()> {
    let path = below(parent, &entry.file_name());
    let metadata = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        metadata => metadata?,
    };
    if metadata.dev() != device {
        return Ok(());
    }
    if metadata.is_dir() {
        return walk(&open(&path, DIRECTORY)?, device, gid, outcome);
    }
    if !metadata.is_file() || metadata.gid() == gid {
        return Ok(());
    }
    let file = open(&path, 0)?;
    if file.metadata()?.is_file() {
        share(&file, gid, outcome)?;
    }
    Ok(())
}

fn share_home(home: &Path, gid: u32) -> io::Result<Outcome> {
    let root = open(home, DIRECTORY)?;
    let mut outcome = Outcome::default();
    walk(&root, root.metadata()?.dev(), gid, &mut outcome)?;
    if let Some(marker) = marker(home) {
        fs::write(marker, format!("{gid}\n"))?;
    }
    Ok(outcome)
}

/// Leaves the walk to its unit, only when a disk still needs it.
pub(super) fn start_pending(user: &str, gid: &str) {
    let Ok(gid) = gid.parse() else { return };
    if pending(Path::new(VOLUMES_ROOT), user, gid).is_empty() {
        return;
    }
    if let Err(reason) = output("systemctl", &["start", "--no-block", UNIT]) {
        eprintln!("the access to the existing files was not checked: {reason}");
    }
}

/// Stops the walk before a disk is unmounted. It starts again from the disks still to do.
pub(super) fn interrupt() {
    let _ = output("systemctl", &["stop", UNIT]);
}

pub async fn run() -> Result<(), String> {
    let Some((user, _, gid)) = owner().await? else {
        return Ok(());
    };
    let gid = gid.parse().map_err(|_| "storage group has no gid")?;
    for home in pending(Path::new(VOLUMES_ROOT), &user, gid) {
        let outcome =
            share_home(&home, gid).map_err(|error| format!("{}: {error}", home.display()))?;
        println!(
            "{}: {} entries given to {GROUP}, {} failed",
            home.display(),
            outcome.changed,
            outcome.failed
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/services/storage/access.rs"]
mod tests;
