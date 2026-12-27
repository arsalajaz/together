//! A release on a real web server, fetched by an app that is a little older.

mod common;

use common::{FILE, Folder, Web, some_place};
use serde_json::json;
use vibe_update::{Obstacle, Offer, UpdateError, Updater, Version};

#[tokio::test]
async fn only_a_newer_version_is_offered() {
    let (web, folder) = (Web::start(), Folder::new());
    let updater = web.updater(Ok(some_place(&folder)), &folder);
    assert!(matches!(
        updater.check().await,
        Err(UpdateError::Refused(404))
    ));
    for (version, offered) in [("0.0.9", false), ("0.1.0", false), ("0.2.0", true)] {
        web.publish(version, b"new", |_| ());
        let offer = updater.check().await.expect("answers");
        assert_eq!(matches!(offer, Offer::Here { .. }), offered, "{version}");
        assert_eq!(offer == Offer::Nothing, !offered, "{version}");
    }
    web.publish("0.2.0", b"new", |file| file["minimumSystem"] = json!("999"));
    let offer = updater.check().await.expect("answers");
    assert_eq!(offer, Offer::NeedsNewerSystem(Version::new(0, 2, 0)));
}

#[tokio::test]
async fn whoever_cannot_replace_the_app_gets_the_installer() {
    let (web, folder) = (Web::start(), Folder::new());
    web.publish("0.2.0", b"new", |_| ());
    let updater = web.updater(Err(Obstacle::Misplaced), &folder);
    assert_eq!(
        updater.check().await.expect("answers"),
        Offer::ByHand {
            version: Version::new(0, 2, 0),
            why: Obstacle::Misplaced,
            installer: format!("{}Vibe-0.2.0.dmg", web.address),
        }
    );
    // After it was tried in vain a few times.
    let waiting = folder.0.join("waiting");
    std::fs::create_dir_all(&waiting).expect("a folder");
    let updater = web.updater(Ok(some_place(&folder)), &folder);
    for (tried, by_hand) in [("0.2.0 2", false), ("0.1.9 3", false), ("0.2.0 3", true)] {
        std::fs::write(waiting.join("tried"), tried).expect("writes");
        let offer = updater.check().await.expect("answers");
        let failed = matches!(
            offer,
            Offer::ByHand {
                why: Obstacle::Failed,
                ..
            }
        );
        assert_eq!(failed, by_hand, "{tried}");
    }
}

/// Gets it, and says what is wrong. On a Mac, what is fetched here cannot be unpacked.
async fn get(updater: &Updater) -> Result<(), UpdateError> {
    let Offer::Here { version, package } = updater.check().await? else {
        panic!("nothing new");
    };
    match updater.prepare(&version, &package).await {
        Err(UpdateError::Unusable(_)) if cfg!(target_os = "macos") => Ok(()),
        other => other.map(drop),
    }
}

fn asked_for_the_file(web: &Web) -> Vec<usize> {
    let mut shelf = web.shelf();
    let asked = std::mem::take(&mut shelf.asked).into_iter();
    asked
        .filter(|(name, _)| name == FILE)
        .map(|(_, from)| from)
        .collect()
}

#[tokio::test]
async fn an_interrupted_download_goes_on_where_it_ended() {
    let (web, folder) = (Web::start(), Folder::new());
    let new: Vec<u8> = (0..300_000_u32).map(|n| (n % 251) as u8).collect();
    let updater = web.updater(Ok(some_place(&folder)), &folder);
    let whole = folder.0.join("waiting").join(FILE);
    for ignores_ranges in [false, true] {
        let _ = std::fs::remove_file(&whole);
        web.publish("0.2.0", &new, |_| ());
        web.shelf().ignores_ranges = ignores_ranges;
        web.shelf().breaks_after = Some(100_000);
        assert!(matches!(get(&updater).await, Err(UpdateError::Network(_))));
        assert!(!whole.exists());
        get(&updater).await.expect("complete now");
        assert_eq!(std::fs::read(&whole).expect("is there"), new);
        // Not fetched again.
        get(&updater).await.expect("still there");
        let asked = asked_for_the_file(&web);
        assert_eq!((asked.len(), asked[0]), (2, 0), "{asked:?}");
        assert!((1..=100_000).contains(&asked[1]), "{asked:?}");
    }
}

#[tokio::test]
async fn a_file_that_is_not_the_one_in_the_list_is_thrown_away() {
    let (web, folder) = (Web::start(), Folder::new());
    let updater = web.updater(Ok(some_place(&folder)), &folder);
    web.publish("0.2.0", b"what was released", |_| ());
    for other in [&b"what was exchanged"[..], b"what was replaced", b"what"] {
        web.shelf().files.insert(FILE.into(), other.to_owned());
        assert!(get(&updater).await.is_err());
        assert!(!folder.0.join("waiting").join(FILE).exists());
    }
    web.publish("0.2.0", b"what was released", |_| ());
    get(&updater).await.expect("the right one, from the start");
}

/// What belongs to a Mac: apps that are folders, and their signatures.
#[cfg(target_os = "macos")]
mod on_a_mac {
    use super::common::on_a_mac::{app, must, packed};
    use super::*;
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Command;
    use vibe_update::Place;

    fn version_of(bundle: &Path) -> String {
        let mut program = Command::new(bundle.join("Contents/MacOS/Vibe"));
        let output = program.arg("--version").output().expect("starts");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[tokio::test]
    async fn the_new_app_takes_the_place_of_the_old_one_when_it_is_closed() {
        let (web, folder) = (Web::start(), Folder::new());
        // Whatever people call it.
        let installed = folder.0.join("My Vibe.app");
        app(&installed, "0.1.0");
        web.publish("0.2.0", &packed(&folder, "0.2.0"), |_| ());
        let place = Place::around(&installed.join("Contents/MacOS/Vibe"));
        let updater = web.updater(place, &folder);
        let Offer::Here { version, package } = updater.check().await.expect("answers") else {
            panic!("nothing new");
        };
        let ready = updater.prepare(&version, &package).await.expect("works");
        assert_eq!(version_of(&installed), "vibe-desktop 0.1.0", "not yet");
        // A second Vibe leaves it alone.
        let second = web.updater(Ok(some_place(&folder)), &folder);
        let busy = second.prepare(&version, &package).await;
        assert!(matches!(busy, Err(UpdateError::Busy)));
        second.tidy();
        ready.install(false).expect("trades places");
        assert_eq!(version_of(&installed), "vibe-desktop 0.2.0");
        must(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&installed),
        );
        // The next start removes the old one.
        assert!(folder.0.join("waiting/new/Vibe.app").exists());
        updater.tidy();
        assert!(!folder.0.join("waiting/new").exists());
    }

    #[tokio::test]
    async fn an_app_that_does_not_work_is_never_installed() {
        let (web, folder) = (Web::start(), Folder::new());
        let installed = folder.0.join("Vibe.app");
        app(&installed, "0.1.0");
        let place = Place::around(&installed.join("Contents/MacOS/Vibe"));
        let updater = web.updater(place, &folder);
        // It is not the version that the list says; then its signature is broken.
        let other = packed(&folder, "0.3.0");
        let program = folder.0.join("made/Vibe.app/Contents/MacOS/Vibe");
        std::fs::write(&program, "#!/bin/sh\necho vibe-desktop 0.2.0\n").expect("writes");
        let file = folder.0.join("broken.zip");
        must(
            Command::new("ditto")
                .args(["-c", "-k", "--keepParent"])
                .args([&folder.0.join("made/Vibe.app"), &file]),
        );
        let broken = std::fs::read(file).expect("is there");
        for wrong in [other, broken] {
            web.publish("0.2.0", &wrong, |_| ());
            let Offer::Here { version, package } = updater.check().await.expect("answers") else {
                panic!("nothing new");
            };
            let refused = updater.prepare(&version, &package).await;
            assert!(matches!(refused, Err(UpdateError::Unusable(_))));
        }
        assert_eq!(version_of(&installed), "vibe-desktop 0.1.0");
    }

    #[test]
    fn an_app_that_cannot_be_replaced_says_why() {
        let folder = Folder::new();
        let around = |app: &str| {
            let bundle = folder.0.join(app);
            std::fs::create_dir_all(&bundle).expect("a folder");
            Place::around(&bundle.join("Contents/MacOS/Vibe"))
        };
        assert!(around("Vibe.app").is_ok());
        assert_eq!(around("target/debug"), Err(Obstacle::Misplaced));
        assert_eq!(
            around("AppTranslocation/6F3A/d/Vibe.app"),
            Err(Obstacle::Misplaced)
        );
        // Belongs to the system.
        let foreign = Path::new("/System/Applications/Calculator.app/Contents/MacOS/Calculator");
        assert!(Place::around(foreign).is_err());
        let locked = folder.0.join("locked");
        std::fs::create_dir_all(locked.join("Vibe.app")).expect("a folder");
        set_permissions(&locked, Permissions::from_mode(0o555)).expect("allowed");
        let place = Place::around(&locked.join("Vibe.app/Contents/MacOS/Vibe"));
        assert_eq!(place, Err(Obstacle::NotAllowed));
        set_permissions(&locked, Permissions::from_mode(0o755)).expect("allowed");
    }
}
