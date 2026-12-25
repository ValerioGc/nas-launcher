use super::*;

fn releases(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn only_a_newer_kernel_of_the_same_flavour_waits() {
    let running = "6.12.117+deb13-amd64";
    assert_eq!(newer(running, &releases(&[running])), None);
    assert_eq!(
        newer(
            running,
            &releases(&["6.12.99+deb13-amd64", running, "6.12.122+deb13-amd64"])
        ),
        Some("6.12.122+deb13-amd64".to_owned())
    );
    assert_eq!(
        newer(running, &releases(&["6.12.122+deb13-cloud-amd64"])),
        None
    );
    assert_eq!(
        newer("6.1.0-9-amd64", &releases(&["6.1.0-28-amd64"])),
        Some("6.1.0-28-amd64".to_owned())
    );
    assert_eq!(newer(running, &[]), None);
}

#[tokio::test]
async fn reads_the_installed_kernels_from_the_boot_folder() {
    let root = std::env::temp_dir().join(format!("nas-kernel-{}", std::process::id()));
    let boot = root.join("boot");
    std::fs::create_dir_all(&boot).expect("folder");
    let running = root.join("osrelease");
    std::fs::write(&running, "6.12.117+deb13-amd64\n").expect("running");
    for name in [
        "vmlinuz-6.12.117+deb13-amd64",
        "vmlinuz-6.12.122+deb13-amd64",
        "initrd.img-6.12.200+deb13-amd64",
    ] {
        std::fs::write(boot.join(name), "").expect("image");
    }
    assert_eq!(
        waiting_in(&running, &boot).await,
        Ok(Some("6.12.122+deb13-amd64".to_owned()))
    );
    assert!(waiting_in(&running, &root.join("missing")).await.is_err());
    std::fs::remove_dir_all(&root).expect("removed");
}
