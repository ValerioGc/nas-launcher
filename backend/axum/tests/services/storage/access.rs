use super::*;
use std::os::unix::fs::symlink;

struct Scratch(PathBuf);

impl Scratch {
    /// A volume with the folder of `valerio`, as the discovery prepares it.
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("nas-storage-access-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let scratch = Self(root);
        fs::create_dir_all(scratch.home()).unwrap();
        chmod(&scratch.home(), 0o2770);
        scratch
    }

    fn home(&self) -> PathBuf {
        self.0.join("v-1/.nas-users/valerio")
    }

    fn gid(&self) -> u32 {
        fs::metadata(self.home()).unwrap().gid()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().mode() & 0o7777
}

#[test]
fn an_entry_of_another_group_gives_the_group_what_its_owner_has() {
    assert_eq!(shared_mode(true, 0o40750, false), Some(0o2770));
    assert_eq!(shared_mode(true, 0o40500, false), Some(0o2550));
    assert_eq!(shared_mode(false, 0o100600, false), Some(0o660));
    assert_eq!(shared_mode(false, 0o100444, false), Some(0o444));
    assert_eq!(shared_mode(false, 0o106755, false), Some(0o775));
}

#[test]
fn an_entry_already_in_the_group_keeps_the_permissions_it_was_given() {
    assert_eq!(shared_mode(true, 0o42770, true), None);
    assert_eq!(shared_mode(true, 0o40700, true), Some(0o2700));
    assert_eq!(shared_mode(false, 0o100600, true), None);
}

#[test]
fn every_folder_passes_the_group_on_and_links_are_not_followed() {
    let scratch = Scratch::new("walk");
    let home = scratch.home();
    let outside = scratch.0.join("outside");
    fs::create_dir_all(home.join("test/deep")).unwrap();
    fs::create_dir(&outside).unwrap();
    for folder in ["test", "test/deep"] {
        chmod(&home.join(folder), 0o770);
    }
    chmod(&outside, 0o700);
    symlink(&outside, home.join("link")).unwrap();
    fs::write(home.join("test/deep/private"), "kept").unwrap();
    chmod(&home.join("test/deep/private"), 0o600);

    let gid = scratch.gid();
    assert_eq!(
        share_home(&home, gid).unwrap(),
        Outcome {
            changed: 2,
            failed: 0
        }
    );
    assert_eq!(mode(&home.join("test")), 0o2770);
    assert_eq!(mode(&home.join("test/deep")), 0o2770);
    assert_eq!(mode(&home.join("test/deep/private")), 0o600);
    assert_eq!(mode(&outside), 0o700);
    assert!(open(&home.join("link"), DIRECTORY).is_err());
}

#[test]
fn a_disk_is_walked_once_and_again_for_another_group() {
    let scratch = Scratch::new("once");
    let gid = scratch.gid();
    assert_eq!(pending(&scratch.0, "valerio", gid), [scratch.home()]);
    assert!(pending(&scratch.0, "someone", gid).is_empty());

    share_home(&scratch.home(), gid).unwrap();
    assert!(pending(&scratch.0, "valerio", gid).is_empty());

    let marker = marker(&scratch.home()).unwrap();
    assert_eq!(marker, scratch.0.join("v-1/.nas-users/.access-valerio"));
    fs::write(marker, "1\n").unwrap();
    assert_eq!(pending(&scratch.0, "valerio", gid), [scratch.home()]);
}

#[test]
fn a_folder_that_does_not_pass_its_group_on_is_not_ready() {
    let scratch = Scratch::new("unready");
    chmod(&scratch.home(), 0o770);
    assert!(pending(&scratch.0, "valerio", scratch.gid()).is_empty());
    assert!(pending(&scratch.0.join("missing"), "valerio", 1).is_empty());
}
