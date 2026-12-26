//! What a frame is, wherever it came from: a decoder, a camera or the test pattern.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    None,
    Cw90,
    Cw180,
    Cw270,
}

impl Rotation {
    pub fn swaps_sides(self) -> bool {
        matches!(self, Self::Cw90 | Self::Cw270)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Matrix {
    Bt601,
    #[default]
    Bt709,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Colour {
    pub matrix: Matrix,
    /// 0 to 255 instead of 16 to 235.
    pub full_range: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Plane<'a> {
    pub data: &'a [u8],
    /// Bytes from one row to the next. Often more than the row itself.
    pub stride: u32,
}

#[derive(Debug, Clone, Copy)]
pub enum Planes<'a> {
    I420 {
        y: Plane<'a>,
        u: Plane<'a>,
        v: Plane<'a>,
    },
    Nv12 {
        y: Plane<'a>,
        uv: Plane<'a>,
    },
}

/// A frame in ordinary memory.
#[derive(Debug, Clone, Copy)]
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    pub planes: Planes<'a>,
    pub colour: Colour,
    pub rotation: Rotation,
}

impl Picture<'_> {
    pub fn chroma_size(&self) -> (u32, u32) {
        (self.width.div_ceil(2), self.height.div_ceil(2))
    }

    /// Whether every plane really holds the rows its size and stride promise.
    pub fn is_complete(&self) -> bool {
        let holds = |plane: &Plane, row: u32, rows: u32| {
            let needed =
                u64::from(plane.stride) * u64::from(rows.saturating_sub(1)) + u64::from(row);
            plane.stride >= row && plane.data.len() as u64 >= needed
        };
        let (cw, ch) = self.chroma_size();
        self.width > 0
            && self.height > 0
            && match &self.planes {
                Planes::I420 { y, u, v } => {
                    holds(y, self.width, self.height) && holds(u, cw, ch) && holds(v, cw, ch)
                }
                Planes::Nv12 { y, uv } => {
                    holds(y, self.width, self.height) && holds(uv, cw * 2, ch)
                }
            }
    }
}

/// How a picture fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Fit {
    /// All of it, with bars if the shapes differ (a shared screen).
    #[default]
    Contain,
    /// Fill the box and crop what sticks out (a face).
    Cover,
}

/// Where a video is shown, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct View {
    pub width: u32,
    pub height: u32,
    pub fit: Fit,
    /// Flip left and right (the self view).
    pub mirror: bool,
}

/// How to draw a frame of one size into a view: the output size and the part of the source
/// it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    /// Fraction of the (turned) source that is visible, centred.
    pub visible: (f32, f32),
    /// Source pixels per output pixel.
    pub shrink: f32,
}

impl Layout {
    /// Never larger than the source: enlarging is left to the final composition, which costs
    /// nothing extra. Sides are even, as 4:2:0 needs.
    pub fn new(source: (u32, u32), rotation: Rotation, view: View) -> Self {
        let (sw, sh) = if rotation.swaps_sides() {
            (source.1, source.0)
        } else {
            source
        };
        let (sw, sh) = (sw.max(1) as f32, sh.max(1) as f32);
        // Before the first layout the size is unknown: use the source's.
        let (vw, vh) = if view.width == 0 || view.height == 0 {
            (sw, sh)
        } else {
            (view.width as f32, view.height as f32)
        };
        let (visible, scale) = match view.fit {
            Fit::Contain => ((1.0, 1.0), (vw / sw).min(vh / sh)),
            Fit::Cover => {
                let scale = (vw / sw).max(vh / sh);
                ((vw / (sw * scale), vh / (sh * scale)), scale)
            }
        };
        let scale = scale.min(1.0);
        let even = |length: f32| ((length / 2.0).round() as u32 * 2).max(2);
        Self {
            width: even(sw * visible.0 * scale),
            height: even(sh * visible.1 * scale),
            visible,
            shrink: 1.0 / scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: u32, height: u32, fit: Fit) -> View {
        View {
            width,
            height,
            fit,
            mirror: false,
        }
    }

    #[test]
    fn contain_keeps_the_whole_picture_and_never_enlarges() {
        let layout = Layout::new((1920, 1080), Rotation::None, view(960, 960, Fit::Contain));
        assert_eq!(
            (layout.width, layout.height, layout.visible),
            (960, 540, (1.0, 1.0))
        );
        assert_eq!(layout.shrink, 2.0);
        let large = Layout::new((640, 360), Rotation::None, view(3000, 2000, Fit::Contain));
        assert_eq!((large.width, large.height, large.shrink), (640, 360, 1.0));
    }

    #[test]
    fn cover_crops_the_longer_side() {
        let layout = Layout::new((1280, 720), Rotation::None, view(200, 200, Fit::Cover));
        assert_eq!((layout.width, layout.height), (200, 200));
        let off = (layout.visible.0 - 0.5625).abs() + (layout.visible.1 - 1.0).abs();
        assert!(off < 1e-4, "{:?}", layout.visible);
    }

    #[test]
    fn a_turned_picture_swaps_its_sides() {
        let layout = Layout::new((1280, 720), Rotation::Cw90, view(0, 0, Fit::Contain));
        assert_eq!((layout.width, layout.height), (720, 1280));
    }

    #[test]
    fn short_planes_are_rejected() {
        let data = vec![0u8; 16 * 16];
        let plane = |stride| Plane {
            data: &data,
            stride,
        };
        let picture = |y, uv| Picture {
            width: 16,
            height: 16,
            planes: Planes::Nv12 { y, uv },
            colour: Colour::default(),
            rotation: Rotation::None,
        };
        assert!(picture(plane(16), plane(16)).is_complete());
        assert!(!picture(plane(17), plane(16)).is_complete());
        assert!(!picture(plane(8), plane(16)).is_complete());
    }
}
