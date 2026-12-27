//! A photo that this person took of somebody in a call: how it can look, what it is called, and
//! where it is saved. It is in memory only, until somebody saves it.

use crate::clock;
use crate::files::write_whole;
use gpui::{App, RenderImage};
use image::{Frame, RgbaImage};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vibe_media::Photo;
use vibe_photo::{PhotoError, Still};
use vibe_render::apply_looks;

/// How large the pictures of the tray are at most, in pixels. Twice what they have on screen.
const SMALL: (u32, u32) = (384, 384);
/// The same for the one that is looked at.
const LARGE: (u32, u32) = (1600, 1200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    Original,
    Enhanced,
    Smooth,
}

impl Version {
    pub const ALL: [Self; 3] = [Self::Original, Self::Enhanced, Self::Smooth];

    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Enhanced => "Enhanced",
            Self::Smooth => "Smooth skin",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::Original => "as their camera took it",
            Self::Enhanced => "enhanced on your computer",
            Self::Smooth => "enhanced on your computer, with smoother skin",
        }
    }
}

/// One version of a photo.
pub struct Print {
    pub version: Version,
    /// What is saved.
    pub jpeg: Arc<Vec<u8>>,
    /// For the tray.
    pub small: Arc<RenderImage>,
}

/// A photo that has arrived.
pub struct Developed {
    pub size: (u32, u32),
    /// The original comes first. Without a real graphics card it is the only one.
    pub prints: Vec<Print>,
    pub shown: Version,
}

impl Developed {
    /// Takes a moment. The looks are made on this computer.
    pub fn new(photo: Photo) -> Result<Self, PhotoError> {
        let still = Still::from_jpeg(&photo.jpeg)?;
        let size = (still.width, still.height);
        let looks = apply_looks(size, &still.rgba)
            .inspect_err(|error| tracing::warn!(%error, "a photo has no looks"))
            .ok();
        let original = Print {
            version: Version::Original,
            jpeg: Arc::new(photo.jpeg),
            small: picture(&still, SMALL),
        };
        let looks = looks.map(|looks| {
            [
                (Version::Enhanced, looks.enhanced),
                (Version::Smooth, looks.smooth),
            ]
        });
        let mut prints = vec![original];
        for (version, rgba) in looks.into_iter().flatten() {
            let still = Still {
                width: size.0,
                height: size.1,
                rgba,
            };
            prints.push(Print {
                version,
                jpeg: Arc::new(still.to_jpeg()?),
                small: picture(&still, SMALL),
            });
        }
        let last = prints.len() > 1;
        Ok(Self {
            size,
            prints,
            shown: if last {
                Version::Enhanced
            } else {
                Version::Original
            },
        })
    }

    pub fn print(&self) -> Option<&Print> {
        self.prints.iter().find(|print| print.version == self.shown)
    }

    pub fn show(&mut self, version: Version) {
        if self.prints.iter().any(|print| print.version == version) {
            self.shown = version;
        }
    }

    /// The version that is shown is the one that is saved. The one that is shown first has the
    /// plain name.
    pub fn file_name(&self, of: &str, taken_at: u64) -> String {
        let first = if self.prints.len() > 1 {
            Version::Enhanced
        } else {
            Version::Original
        };
        let version = (self.shown != first).then_some(self.shown);
        file_name(of, &clock::for_file_names(taken_at), version)
    }
}

/// Large enough to look at closely.
pub fn enlarge(jpeg: &[u8]) -> Result<Arc<RenderImage>, PhotoError> {
    Ok(picture(&Still::from_jpeg(jpeg)?, LARGE))
}

fn picture(still: &Still, most: (u32, u32)) -> Arc<RenderImage> {
    let still = still.fit_within(most);
    let mut pixels = still.rgba;
    // GPUI expects BGRA in this type, whatever its name says.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frames = RgbaImage::from_raw(still.width, still.height, pixels).map(Frame::new);
    Arc::new(RenderImage::new(frames.into_iter().collect::<Vec<_>>()))
}

/// "Photo of Bob 2026-12-19 at 14.05.09.jpg", as `photoFileName` of the web app has it.
fn file_name(of: &str, when: &str, version: Option<Version>) -> String {
    let safe = |letter: char| !letter.is_control() && !r#"\/:*?"<>|"#.contains(letter);
    let letters: String = of
        .chars()
        .map(|letter| if safe(letter) { letter } else { ' ' })
        .collect();
    let mut name = letters.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((end, _)) = name.char_indices().nth(40) {
        name.truncate(end);
    }
    let name = match name.trim() {
        "" => "someone",
        name => name,
    };
    let version = version.map(|version| format!(" ({})", version.name().to_lowercase()));
    format!("Photo of {name} {when}{}.jpg", version.unwrap_or_default())
}

/// Asks where to save a photo, and saves it there. `None`: the person did not want to after all.
pub fn save(
    name: &str,
    folder: Option<&Path>,
    jpeg: Arc<Vec<u8>>,
    cx: &App,
) -> impl Future<Output = Option<io::Result<PathBuf>>> + use<> {
    let place = ask(&folder.map_or_else(downloads, Path::to_owned), name, cx);
    let background = cx.background_executor().clone();
    async move {
        let mut path = match place.await? {
            Ok(path) => path,
            Err(error) => return Some(Err(error)),
        };
        if path.extension().is_none() {
            path.set_extension("jpg");
        }
        let written = background.spawn(async move {
            write_whole(&path, &jpeg)?;
            Ok(path)
        });
        Some(written.await)
    }
}

fn downloads() -> PathBuf {
    let home = if cfg!(target_os = "windows") {
        "USERPROFILE"
    } else {
        "HOME"
    };
    let home = PathBuf::from(std::env::var_os(home).unwrap_or_default());
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// The system's own dialog.
fn ask(
    folder: &Path,
    name: &str,
    cx: &App,
) -> impl Future<Output = Option<io::Result<PathBuf>>> + use<> {
    #[cfg(feature = "synthetic")]
    let pretended = pretend::answer(name);
    #[cfg(not(feature = "synthetic"))]
    let pretended: Option<Option<PathBuf>> = None;
    let asked = pretended
        .is_none()
        .then(|| cx.prompt_for_new_path(folder, Some(name)));
    async move {
        if let Some(answer) = pretended {
            return answer.map(Ok);
        }
        match asked?.await {
            Ok(Ok(path)) => path.map(Ok),
            Ok(Err(error)) => Some(Err(io::Error::other(error))),
            Err(_) => None,
        }
    }
}

/// Somebody who answers the dialog, for the walkthrough.
#[cfg(feature = "synthetic")]
pub mod pretend {
    use parking_lot::Mutex;
    use std::path::PathBuf;

    #[derive(Default)]
    struct Dialog {
        /// `None`: they cancel.
        folder: Option<PathBuf>,
        asked: Vec<String>,
    }

    static DIALOG: Mutex<Option<Dialog>> = Mutex::new(None);

    /// From now on everything goes to this folder under the name that is offered.
    pub fn save_in(folder: Option<PathBuf>) {
        DIALOG.lock().get_or_insert_default().folder = folder;
    }

    /// The names that were offered.
    pub fn asked() -> Vec<String> {
        let dialog = DIALOG.lock();
        dialog.as_ref().map(|d| d.asked.clone()).unwrap_or_default()
    }

    pub(super) fn answer(name: &str) -> Option<Option<PathBuf>> {
        let mut dialog = DIALOG.lock();
        let dialog = dialog.as_mut()?;
        dialog.asked.push(name.to_owned());
        Some(dialog.folder.as_ref().map(|folder| folder.join(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-12-19 at 09.05.07";

    /// The same cases as in `apps/web/test/call-photos.test.ts`.
    #[test]
    fn a_photo_is_named_after_the_person_and_the_time() {
        let name = |of: &str| file_name(of, AT, None);
        assert_eq!(name("Bob"), "Photo of Bob 2026-12-19 at 09.05.07.jpg");
        assert_eq!(
            name("a/b\\c:d*e?\"f<g>h|i\u{7}"),
            "Photo of a b c d e f g h i 2026-12-19 at 09.05.07.jpg"
        );
        assert_eq!(name("  ../  "), "Photo of .. 2026-12-19 at 09.05.07.jpg");
        assert_eq!(name("///"), "Photo of someone 2026-12-19 at 09.05.07.jpg");
        assert_eq!(
            file_name("Bob", AT, Some(Version::Smooth)),
            "Photo of Bob 2026-12-19 at 09.05.07 (smooth skin).jpg"
        );
        assert_eq!(
            name(&"李".repeat(60))
                .chars()
                .filter(|c| *c == '李')
                .count(),
            40
        );
    }

    #[test]
    fn what_is_shown_is_what_is_saved() {
        let still = Still {
            width: 640,
            height: 480,
            rgba: [90, 120, 60, 255].repeat(640 * 480),
        };
        let photo = Photo {
            jpeg: still.to_jpeg().unwrap(),
            width: 640,
            height: 480,
        };
        let mut photo = Developed::new(photo).unwrap();
        assert_eq!(photo.size, (640, 480));
        let versions: Vec<_> = photo.prints.iter().map(|print| print.version).collect();
        let name = |photo: &Developed| photo.file_name("Bob", 1_766_000_000_000);
        if versions == Version::ALL {
            assert_eq!(photo.shown, Version::Enhanced);
            assert!(!name(&photo).contains('('));
            photo.show(Version::Original);
            assert!(name(&photo).ends_with(" (original).jpg"));
            photo.show(Version::Smooth);
            assert!(name(&photo).ends_with(" (smooth skin).jpg"));
        }
        // Where this computer cannot make the looks.
        photo.show(Version::Original);
        photo.prints.truncate(1);
        photo.show(Version::Enhanced);
        assert_eq!(photo.shown, Version::Original);
        assert!(!name(&photo).contains('('));
        for print in &photo.prints {
            assert!(print.jpeg.starts_with(&[0xff, 0xd8, 0xff]));
            assert!(print.small.size(0).width.0 <= 384);
        }
    }

    #[test]
    fn something_else_than_a_photo_is_none() {
        let photo = Photo {
            jpeg: b"\xff\xd8\xff and nothing more".to_vec(),
            width: 640,
            height: 480,
        };
        assert!(Developed::new(photo).is_err());
    }
}
