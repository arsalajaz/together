//! Pictures that are part of the program itself.

use gpui::{AssetSource, RenderImage, SharedString, Styled, Svg, px, svg};
use image::{Frame, ImageFormat};
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

macro_rules! icons {
    ($($name:ident = $file:literal),* $(,)?) => {
        /// Lucide icons, the set the web app uses. Their licence is in `assets/icons/LICENSE`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            fn path(self) -> &'static str {
                match self { $(Self::$name => concat!("icons/", $file, ".svg")),* }
            }
        }

        const FILES: &[(&str, &[u8])] = &[$((
            concat!("icons/", $file, ".svg"),
            include_bytes!(concat!("../assets/icons/", $file, ".svg")),
        )),*];
    };
}

icons! {
    Activity = "activity",
    AppWindow = "app-window",
    ArrowRight = "arrow-right",
    Camera = "camera",
    Check = "check",
    ChevronDown = "chevron-down",
    CircleCheck = "circle-check",
    Copy = "copy",
    Crown = "crown",
    Download = "download",
    Ellipsis = "ellipsis",
    Eye = "eye",
    EyeOff = "eye-off",
    External = "external-link",
    Film = "film",
    Globe = "globe",
    Headphones = "headphones",
    Keyboard = "keyboard",
    Layout = "layout-dashboard",
    Link = "link",
    Loader = "loader-circle",
    Lock = "lock",
    LogOut = "log-out",
    Maximize = "maximize",
    MessageCircle = "message-circle",
    Mic = "mic",
    MicOff = "mic-off",
    Minimize = "minimize",
    MinimizeSmall = "minimize-2",
    Monitor = "monitor",
    MonitorUp = "monitor-up",
    MonitorX = "monitor-x",
    Pause = "pause",
    Phone = "phone",
    PhoneOff = "phone-off",
    PictureInPicture = "picture-in-picture-2",
    Pin = "pin",
    PinOff = "pin-off",
    Play = "play",
    Puzzle = "puzzle",
    Refresh = "refresh-cw",
    Return = "square-arrow-out-up-left",
    SkipBack = "rotate-ccw",
    SkipAhead = "rotate-cw",
    Send = "send-horizontal",
    Settings = "settings",
    ShareOut = "share-2",
    Sliders = "sliders-horizontal",
    Sparkles = "sparkles",
    Theater = "rectangle-horizontal",
    TriangleAlert = "triangle-alert",
    Unplug = "unplug",
    UserMinus = "user-minus",
    UserPlus = "user-plus",
    Users = "users",
    Video = "video",
    VideoOff = "video-off",
    VolumeLow = "volume-1",
    VolumeOff = "volume-x",
    VolumeOn = "volume-2",
    X = "x",
}

/// An icon. It needs a `text_color` of its own: without one, nothing is drawn.
pub fn icon(icon: Icon) -> Svg {
    svg().path(icon.path()).size(px(18.0)).flex_none()
}

/// The web app's illustration. Its lower third fades into the page there; here it ends before.
/// `None` only if the file in the program were damaged.
pub fn living_room() -> Option<Arc<RenderImage>> {
    const FILE: &[u8] = include_bytes!("../../../../web/public/images/living-room.webp");
    const KEPT: f32 = 0.62;
    static PICTURE: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    let load = || {
        let picture = image::load_from_memory_with_format(FILE, ImageFormat::WebP).ok()?;
        let height = (picture.height() as f32 * KEPT) as u32;
        let mut picture = picture.crop_imm(0, 0, picture.width(), height).into_rgba8();
        // GPUI expects BGRA in this type, whatever its name says.
        for pixel in picture.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
    };
    PICTURE.get_or_init(load).clone()
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let file = FILES.iter().find(|(name, _)| *name == path);
        Ok(file.map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let names = FILES.iter().map(|(name, _)| *name);
        Ok(names
            .filter(|name| name.starts_with(path))
            .map(Into::into)
            .collect())
    }
}
