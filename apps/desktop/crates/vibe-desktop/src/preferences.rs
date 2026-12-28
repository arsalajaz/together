//! What the person chose, kept on this computer for the next time.
//!
//! Only choices: never a room, a session, or anything that was said or shown in one. A choice
//! says how something starts, never that it does. Nothing here turns on a camera or a capture.

use crate::files::write_whole;
use crate::layout::{Arrangement, COLUMN, Corner, ROW, SelfView, Strip};
use gpui::{App, AppContext as _, BorrowAppContext as _, Global};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vibe_media::CallMode;
use vibe_protocol::quality::QualitySettings;
use vibe_protocol::validate_display_name;

/// Of the file. Another one is not read, and what it says does not count.
const VERSION: u64 = 1;

/// Far more than all choices take. A larger file is not ours.
const LARGEST: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Light or dark, whatever the rest of the computer is.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    /// Filled in on the first screen. Empty until somebody has used it.
    pub display_name: String,
    pub appearance: Appearance,
    pub quality: QualitySettings,
    pub share_sound: bool,
    /// Of what others share, from 0 to 1.
    pub film_volume: f32,
    /// What others share is made better on this computer, as far as it can.
    pub enhance_film: bool,
    /// Technical numbers next to the people.
    pub connection_details: bool,
    /// What a call starts with. Nothing is turned on before the person opens one.
    pub call_microphone: bool,
    pub call_camera: bool,
    /// Which ones. `None`: whichever the system prefers.
    pub microphone: Option<String>,
    pub speakers: Option<String>,
    pub camera: Option<String>,
    /// Filters typing, fans and other sounds out of the microphone.
    pub noise_reduction: bool,
    /// How much of the connection calls may use.
    pub call_mode: CallMode,
    /// The others in a call may take photos of this person, who sees who did.
    pub call_allow_photos: bool,
    /// The cameras of the others are made better on this computer.
    pub enhance_cameras: bool,
    /// Who is where during a call.
    pub call_layout: Arrangement,
    pub strip: Strip,
    /// The width of a column of tiles, and the height of a row.
    pub strip_width: f32,
    pub strip_height: f32,
    pub self_view: SelfView,
    pub floating_corner: Corner,
    /// Cameras cover their whole place. What is shared never does.
    pub fill_cameras: bool,
    /// New versions are fetched and installed without a question.
    pub update_by_itself: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            appearance: Appearance::System,
            quality: QualitySettings::default(),
            share_sound: true,
            film_volume: 1.0,
            enhance_film: false,
            connection_details: false,
            call_microphone: true,
            call_camera: false,
            microphone: None,
            speakers: None,
            camera: None,
            noise_reduction: true,
            call_mode: CallMode::Auto,
            call_allow_photos: true,
            enhance_cameras: false,
            call_layout: Arrangement::Auto,
            strip: Strip::Right,
            strip_width: COLUMN.2,
            strip_height: ROW.2,
            self_view: SelfView::Floating,
            floating_corner: Corner::BottomRight,
            fill_cameras: true,
            update_by_itself: true,
        }
    }
}

impl Preferences {
    fn is_valid(&self) -> bool {
        /// Far more than any system uses.
        const LONGEST_ID: usize = 1_000;
        let name = &self.display_name;
        let device = |id: &Option<String>| {
            id.as_ref()
                .is_none_or(|id| (1..=LONGEST_ID).contains(&id.len()))
        };
        (name.is_empty() || validate_display_name(name).as_ref() == Ok(name))
            && (0.0..=1.0).contains(&self.film_volume)
            && device(&self.microphone)
            && device(&self.speakers)
            && device(&self.camera)
            && (COLUMN.0..=COLUMN.1).contains(&self.strip_width)
            && (ROW.0..=ROW.1).contains(&self.strip_height)
    }

    /// Takes every stored choice that still makes sense, and the default for every other one.
    fn restore(stored: &[u8]) -> Self {
        let mut good = json!(Self::default());
        let mut best = Self::default();
        let stored = match serde_json::from_slice::<Map<String, Value>>(stored) {
            Ok(file) if file.get("version") == Some(&json!(VERSION)) => file,
            _ => return best,
        };
        let Some(Value::Object(stored)) = stored.get("preferences") else {
            return best;
        };
        for (key, value) in stored {
            let Some(place) = good.get_mut(key) else {
                continue; // From an older or a newer version.
            };
            let before = std::mem::replace(place, value.clone());
            match serde_json::from_value::<Self>(good.clone()) {
                Ok(tried) if tried.is_valid() => best = tried,
                _ => good[key] = before,
            }
        }
        best
    }

    fn to_bytes(&self) -> Vec<u8> {
        let file = json!({ "version": VERSION, "preferences": self });
        serde_json::to_vec_pretty(&file).unwrap_or_default()
    }
}

/// Where the choices of one profile are kept.
struct Place {
    path: PathBuf,
    /// The newest change that has been written, so that a slow older one cannot undo it.
    written: Mutex<u64>,
}

impl Place {
    fn read(&self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(&self.path)?
            .take(LARGEST + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LARGEST {
            return Err(io::Error::other("too large"));
        }
        Ok(bytes)
    }

    /// Either the old file stays, or the new one is complete.
    fn write(&self, change: u64, bytes: &[u8]) -> io::Result<()> {
        let mut written = self.written.lock();
        if *written >= change {
            return Ok(());
        }
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        write_whole(&self.path, bytes)?;
        *written = change;
        Ok(())
    }
}

/// The choices of this profile, and where they go when they change.
pub struct Store {
    now: Preferences,
    changes: u64,
    place: Option<Arc<Place>>,
}

impl Global for Store {}

impl Store {
    /// For tests, and when this computer has no place for them: forgotten in the end.
    pub fn forgetful(now: Preferences) -> Self {
        Self {
            now,
            changes: 0,
            place: None,
        }
    }

    /// The choices in this file, as far as they can be read.
    pub fn at(path: PathBuf) -> Self {
        let place = Place {
            path,
            written: Mutex::new(0),
        };
        let now = match place.read() {
            Ok(bytes) => Preferences::restore(&bytes),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(kind = %error.kind(), "saved choices could not be read");
                }
                Preferences::default()
            }
        };
        Self {
            now,
            changes: 0,
            place: Some(Arc::new(place)),
        }
    }

    /// The choices of one profile of this person, or of the one without a name.
    pub fn of_profile(profile: Option<&str>) -> Self {
        match folder() {
            Some(folder) => Self::at(folder.join(file_name(profile))),
            None => Self::forgetful(Preferences::default()),
        }
    }

    /// Fills in a name when there is none yet.
    #[must_use]
    pub fn named(mut self, name: &str) -> Self {
        if self.now.display_name.is_empty() {
            self.now.display_name = validate_display_name(name).unwrap_or_default();
        }
        self
    }

    fn save(&self) -> Option<impl Future<Output = ()> + Send + use<>> {
        let place = self.place.clone()?;
        let (change, bytes) = (self.changes, self.now.to_bytes());
        Some(async move {
            if let Err(error) = place.write(change, &bytes) {
                tracing::warn!(kind = %error.kind(), "choices could not be saved");
            }
        })
    }
}

/// What the person chose, or the defaults.
pub fn preferences(cx: &App) -> &Preferences {
    &cx.global::<Store>().now
}

/// Changes a choice and saves it. Whoever observes the [`Store`] hears of it.
pub fn choose(cx: &mut App, change: impl FnOnce(&mut Preferences)) {
    let mut changed = cx.global::<Store>().now.clone();
    change(&mut changed);
    if changed == cx.global::<Store>().now || !changed.is_valid() {
        return;
    }
    cx.update_global::<Store, _>(|store, _| {
        store.now = changed;
        store.changes += 1;
    });
    if let Some(saving) = cx.global::<Store>().save() {
        cx.background_spawn(saving).detach();
    }
}

/// Must run once. Whatever was still being saved is saved before the app ends.
pub fn start(cx: &mut App, store: Store) {
    cx.set_global(store);
    cx.on_app_quit(|cx| {
        let store = cx.global::<Store>();
        let saving = (store.changes > 0).then(|| store.save()).flatten();
        async move {
            if let Some(saving) = saving {
                saving.await;
            }
        }
    })
    .detach();
}

fn folder() -> Option<PathBuf> {
    let (root, rest) = if cfg!(target_os = "macos") {
        ("HOME", "Library/Application Support/Vibe")
    } else {
        ("APPDATA", "Vibe")
    };
    let root = std::env::var_os(root).filter(|root| !root.is_empty())?;
    Some(Path::new(&root).join(rest))
}

/// One file per profile. Different names never share one, also where capitals do not count and
/// whatever characters are in them.
fn file_name(profile: Option<&str>) -> String {
    /// File systems allow 255.
    const LONGEST: usize = 150;
    let Some(profile) = profile else {
        return "preferences.json".into();
    };
    let mut name = String::from("profile-");
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in profile.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'-' => name.push(char::from(byte)),
            _ => name += &format!("_{byte:02x}"),
        }
    }
    if name.len() > LONGEST {
        name.truncate(LONGEST);
        name += &format!("_{hash:016x}");
    }
    name + ".json"
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, UpdateGlobal as _};
    use std::sync::atomic::{AtomicU32, Ordering};
    use vibe_protocol::quality::PresetId;

    /// A folder of its own, gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("vibe-preferences-{}-{number}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn file(&self) -> PathBuf {
            self.0.join("deeper").join("preferences.json")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn chosen() -> Preferences {
        Preferences {
            display_name: "Éva".into(),
            appearance: Appearance::Dark,
            quality: QualitySettings::preset(PresetId::P720F30),
            share_sound: false,
            film_volume: 0.35,
            enhance_film: true,
            connection_details: true,
            call_microphone: false,
            call_camera: true,
            microphone: Some("Headset".into()),
            speakers: Some("Headphones".into()),
            camera: None,
            noise_reduction: false,
            call_mode: CallMode::Saver,
            call_allow_photos: false,
            enhance_cameras: true,
            call_layout: Arrangement::Spotlight,
            strip: Strip::Bottom,
            strip_width: 300.0,
            strip_height: 90.0,
            self_view: SelfView::Tile,
            floating_corner: Corner::TopLeft,
            fill_cameras: false,
            update_by_itself: false,
        }
    }

    #[gpui::test]
    fn choices_are_there_again_the_next_time(cx: &mut TestAppContext) {
        let folder = Folder::new();
        cx.update(|cx| {
            start(cx, Store::at(folder.file()));
            assert_eq!(preferences(cx), &Preferences::default());
            choose(cx, |now| *now = chosen());
        });
        cx.run_until_parked();
        assert_eq!(Store::at(folder.file()).now, chosen());
        let left = std::fs::read_dir(folder.file().parent().expect("a folder"))
            .expect("exists")
            .count();
        assert_eq!(left, 1, "nothing but the file itself");
    }

    #[gpui::test]
    fn an_older_change_never_replaces_a_newer_one(cx: &mut TestAppContext) {
        let folder = Folder::new();
        cx.update(|cx| {
            start(cx, Store::at(folder.file()));
            let mut saves = Vec::new();
            for sound in [false, true, false] {
                Store::update_global(cx, |store, _| {
                    store.now.share_sound = sound;
                    store.changes += 1;
                    saves.extend(store.save());
                });
            }
            saves
        })
        .into_iter()
        .rev()
        .for_each(futures_executor);
        assert!(!Store::at(folder.file()).now.share_sound);
    }

    fn futures_executor(save: impl Future<Output = ()>) {
        use futures_util::FutureExt as _;
        assert!(save.now_or_never().is_some(), "writes without waiting");
    }

    #[test]
    fn one_wrong_choice_does_not_take_the_others_with_it() {
        let mut file: Value = serde_json::from_slice(&chosen().to_bytes()).expect("parses");
        file["preferences"]["appearance"] = json!("plaid");
        file["preferences"]["quality"]["presetId"] = json!(7);
        file["preferences"]["filmVolume"] = json!(11);
        file["preferences"]["fromTheFuture"] = json!([1, 2, 3]);
        file["preferences"]["camera"] = json!("");
        file["preferences"]["stripWidth"] = json!(5_000);
        file["preferences"]["floatingCorner"] = json!("middle");
        let restored = Preferences::restore(file.to_string().as_bytes());
        assert_eq!(restored.display_name, "Éva");
        assert!(!restored.share_sound);
        assert_eq!(restored.appearance, Appearance::System);
        assert_eq!(restored.quality, QualitySettings::default());
        assert_eq!(restored.film_volume, 1.0);
        assert!(restored.connection_details);
        assert_eq!(restored.microphone.as_deref(), Some("Headset"));
        assert_eq!(restored.speakers.as_deref(), Some("Headphones"));
        assert_eq!(restored.camera, None);
        assert_eq!((restored.strip_width, restored.strip_height), (224.0, 90.0));
        assert_eq!(restored.floating_corner, Corner::BottomRight);
        assert_eq!(restored.strip, Strip::Bottom);
        assert!(restored.call_camera && !restored.call_microphone);
    }

    #[test]
    fn a_damaged_or_foreign_file_means_the_defaults() {
        let name = "x".repeat(33);
        for file in [
            String::new(),
            "{".into(),
            "[]".into(),
            r#"{"version":1}"#.into(),
            r#"{"version":2,"preferences":{"displayName":"Eva"}}"#.into(),
            format!(r#"{{"version":1,"preferences":{{"displayName":"{name}"}}}}"#),
            r#"{"version":1,"preferences":{"displayName":"a\u0000b"}}"#.into(),
        ] {
            let restored = Preferences::restore(file.as_bytes());
            assert_eq!(restored, Preferences::default(), "{file}");
        }
    }

    #[test]
    fn an_enormous_file_is_not_read() {
        let folder = Folder::new();
        std::fs::create_dir_all(folder.file().parent().expect("a folder")).expect("a folder");
        let mut bytes = chosen().to_bytes();
        bytes.resize(LARGEST as usize + 1, b' ');
        std::fs::write(folder.file(), bytes).expect("writes");
        assert_eq!(Store::at(folder.file()).now, Preferences::default());
    }

    #[test]
    fn every_profile_has_its_own_file() {
        let long = "ä".repeat(200);
        let longer = "ä".repeat(201);
        let names = [
            None,
            Some("alice"),
            Some("Alice"),
            Some("../alice"),
            Some("a/b"),
            Some("a_2fb"),
            Some(""),
            Some(&long),
            Some(&longer),
        ]
        .map(file_name);
        for (index, name) in names.iter().enumerate() {
            assert!(
                name.len() < 255 && !name.contains(['/', '\\', ':']),
                "{name}"
            );
            let lower = name.to_lowercase();
            let same = names.iter().filter(|n| n.to_lowercase() == lower).count();
            assert_eq!(same, 1, "{index}: {name}");
        }
    }

    #[test]
    fn a_profile_fills_in_its_name_until_there_is_a_chosen_one() {
        let store = Store::forgetful(Preferences::default()).named("Alice");
        assert_eq!(store.now.display_name, "Alice");
        let store = Store::forgetful(chosen()).named("Alice");
        assert_eq!(store.now.display_name, "Éva");
    }
}
