//! New versions of the app: hearing of one, getting it, and putting it in the old one's place.
//!
//! Where something comes from proves nothing here. The list of a release is signed with a key
//! that only whoever releases Vibe has, and it holds the checksum of every file. So neither the
//! server that keeps the files nor anybody on the way to it can put in something else, or offer
//! an old version as a new one.
//!
//! Nothing is replaced while the app runs. A new version waits in a folder of its own until
//! [`Ready::install`], the last thing an app does.

mod folder;
mod place;
mod release;
mod source;

pub use place::{Obstacle, Place};
pub use release::{Package, Release};
pub use semver::Version;
pub use source::Source;

use folder::Folder;
use std::path::PathBuf;

/// After this many tries that changed nothing, the person is asked to install it themselves.
const TRIES: u32 = 3;

/// None of them says an address: they are written to the log.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("no answer: {0}")]
    Network(&'static str),
    #[error("the server answered with {0}")]
    Refused(u16),
    #[error("the list of the release is not signed by Vibe")]
    Untrusted,
    #[error("the list of the release makes no sense: {0}")]
    Unreadable(&'static str),
    #[error("the file is not the one in the list")]
    Damaged,
    #[error("another Vibe is getting it")]
    Busy,
    #[error("the new version does not work here: {0}")]
    Unusable(String),
    #[error("{0}")]
    Storage(#[from] std::io::Error),
}

/// What there is for this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// This is the newest version.
    Nothing,
    /// There is a newer one that this version of the system cannot run.
    NeedsNewerSystem(Version),
    /// The app cannot replace itself. `installer` is the address of a file that can.
    ByHand {
        version: Version,
        why: Obstacle,
        installer: String,
    },
    /// [`Updater::prepare`] gets it.
    Here { version: Version, package: Package },
}

pub struct Updater {
    source: Source,
    place: Result<Place, Obstacle>,
    folder: PathBuf,
    running: Version,
}

impl Updater {
    /// `folder` keeps what is not installed yet. Nothing else may be in it.
    pub fn new(
        source: Source,
        place: Result<Place, Obstacle>,
        folder: PathBuf,
        running: Version,
    ) -> Self {
        let place = place.and_then(|place| place.within_reach_of(&folder));
        Self {
            source,
            place,
            folder,
            running,
        }
    }

    /// For the app that is running now. `None` if it was built without an address for updates,
    /// like every development build.
    pub fn of_this_app(version: &str) -> Option<Self> {
        let source = Source::built_in()?;
        let running = Version::parse(version).ok()?;
        let folder = place::waiting_room()?;
        Some(Self::new(source, Place::of_this_app(), folder, running))
    }

    /// Removes what the last update left behind. The old version still ran when it was replaced.
    pub fn tidy(&self) {
        match Folder::open(&self.folder) {
            Ok(_) | Err(UpdateError::Busy) => {}
            Err(error) => tracing::warn!(%error, "old updates could not be removed"),
        }
    }

    pub async fn check(&self) -> Result<Offer, UpdateError> {
        let release = self.source.latest().await?;
        let version = release.version.clone();
        let Some(package) = release.for_this_computer() else {
            return Ok(Offer::Nothing);
        };
        if version <= self.running {
            return Ok(Offer::Nothing);
        }
        if package.minimum_system > place::system() {
            return Ok(Offer::NeedsNewerSystem(version));
        }
        let why = match &self.place {
            Err(why) => Some(*why),
            Ok(_) if folder::tries(&self.folder, &version) >= TRIES => Some(Obstacle::Failed),
            Ok(_) => None,
        };
        Ok(match why {
            Some(why) => Offer::ByHand {
                version,
                why,
                installer: self.source.address_of(&package.installer)?,
            },
            None => Offer::Here {
                version,
                package: package.clone(),
            },
        })
    }

    /// Gets it and makes sure that it works. Dropped halfway, it goes on from there next time.
    pub async fn prepare(
        &self,
        version: &Version,
        package: &Package,
    ) -> Result<Ready, UpdateError> {
        let Ok(place) = self.place.clone() else {
            return Err(UpdateError::Unusable("nowhere to put it".into()));
        };
        let folder = Folder::open(&self.folder)?;
        folder.keep_only(&package.name);
        let file = self.source.get(package, &folder).await?;
        let version = version.clone();
        // Unpacking takes a second or two.
        tokio::task::spawn_blocking(move || {
            let new = place.stage(&file, &folder, &version)?;
            Ok(Ready {
                version,
                place,
                new,
                folder,
            })
        })
        .await
        .map_err(|_| UpdateError::Unusable("it could not be unpacked".into()))?
    }
}

/// A new version that only has to be put in place. Meanwhile no other Vibe touches it.
#[derive(Debug)]
pub struct Ready {
    version: Version,
    place: Place,
    new: PathBuf,
    folder: Folder,
}

impl Ready {
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// The last thing the app does: on Windows, the installer waits until it is gone. With
    /// `restart`, the new version opens by itself.
    pub fn install(self, restart: bool) -> Result<(), UpdateError> {
        // Counted before, because whether it worked is only known the next time.
        self.folder.count_try(&self.version)?;
        self.place.install(&self.new, restart)?;
        Ok(())
    }
}
