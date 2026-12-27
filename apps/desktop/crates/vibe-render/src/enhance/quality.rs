//! How much is done to a video: as much as this computer can do in time.
//!
//! The rules and the numbers are those of `apps/web/lib/video-enhancement/quality.ts`.

use crate::frame::Fit;
use std::collections::HashMap;

/// What is done to a picture, from nothing to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Level {
    /// Nothing: even the least was too much.
    Original,
    /// One or two passes at the picture's own size.
    Filters,
    /// Also twice as wide and high, by a network of this size.
    Small,
    Medium,
    Large,
}

const LEVELS: [Level; 5] = [
    Level::Original,
    Level::Filters,
    Level::Small,
    Level::Medium,
    Level::Large,
];
const FILTERS: usize = 1;

/// How long a network that was too slow for a picture is not tried again on one of that size.
const RETRY_MS: f32 = 60_000.0;

/// Whether the picture would be enlarged on screen. One that fits into its place is limited by
/// the smaller scale, one that covers it by the larger.
pub(crate) fn needs_upscale(
    (width, height): (u32, u32),
    (across, down): (u32, u32),
    fit: Fit,
    largest_texture: u32,
) -> bool {
    let scales = (
        across as f32 / width.max(1) as f32,
        down as f32 / height.max(1) as f32,
    );
    let scale = match fit {
        Fit::Contain => scales.0.min(scales.1),
        Fit::Cover => scales.0.max(scales.1),
    };
    u64::from(width) * u64::from(height) <= 1920 * 1080
        && 2 * width.max(height) <= largest_texture
        && scale >= 1.1
}

/// Measures while the video runs. It begins with the filters and tries one larger network at a
/// time. What a network costs grows with the picture, so this remembers for each of them the
/// largest picture that it kept up with, and the smallest that it did not. The pictures of a
/// call change their size often: the next size begins with what is known to work.
#[derive(Debug)]
pub(crate) struct AutoQuality {
    index: usize,
    ceiling: usize,
    frames: u32,
    late: u32,
    load: f32,
    pixels: u32,
    elapsed: f32,
    has_networks: bool,
    kept: HashMap<usize, u32>,
    fell: HashMap<usize, (u32, f32)>,
    pub upscale: bool,
}

impl AutoQuality {
    pub fn new(upscale: bool) -> Self {
        Self {
            index: FILTERS,
            ceiling: if upscale { LEVELS.len() - 1 } else { FILTERS },
            frames: 0,
            late: 0,
            load: 0.0,
            pixels: 0,
            elapsed: 0.0,
            has_networks: true,
            kept: HashMap::new(),
            fell: HashMap::new(),
            upscale,
        }
    }

    pub fn level(&self) -> Level {
        LEVELS[self.index]
    }

    fn select(&mut self, index: usize) {
        self.index = index;
        // The first two do not count: they wait for what is made for them.
        self.count_from(0);
    }

    fn count_from(&mut self, frames: u32) {
        self.frames = frames;
        self.late = 0;
        self.load = 0.0;
    }

    fn fails(&self, index: usize, pixels: u32) -> bool {
        let fell = self.fell.get(&index);
        fell.is_some_and(|(most, at)| *most <= pixels && self.elapsed - at < RETRY_MS)
    }

    /// Begins with this level, whatever the size.
    pub fn trust(&mut self, level: Level) {
        let index = LEVELS.iter().position(|known| *known == level);
        self.kept.insert(index.unwrap_or(FILTERS), u32::MAX);
    }

    /// The pictures, or their place on screen, have another size.
    pub fn resize(&mut self, pixels: u32, upscale: bool) {
        self.pixels = pixels;
        self.upscale = upscale;
        if self.index == 0 {
            return;
        }
        let mut ceiling = if upscale && self.has_networks {
            LEVELS.len() - 1
        } else {
            FILTERS
        };
        while ceiling > FILTERS && self.fails(ceiling, pixels) {
            ceiling -= 1;
        }
        let known = |index: &usize| self.kept.get(index).is_some_and(|most| *most >= pixels);
        let start = (FILTERS + 1..=ceiling).rev().find(known);
        self.ceiling = ceiling;
        self.select(start.unwrap_or(FILTERS));
    }

    /// There are no networks here. The filters still work.
    pub fn filters_only(&mut self) {
        self.has_networks = false;
        self.ceiling = FILTERS;
        self.select(FILTERS);
    }

    /// One picture took `render_ms`, and they come every `frame_ms`. `missed`: another one was
    /// thrown away meanwhile.
    pub fn observe(&mut self, render_ms: f32, frame_ms: f32, missed: bool) {
        if self.index == 0 {
            return;
        }
        self.elapsed += frame_ms.min(1_000.0);
        self.frames += 1;
        if self.frames <= 2 {
            return;
        }
        let budget = frame_ms.clamp(1_000.0 / 60.0, 1_000.0 / 24.0);
        self.load += render_ms / budget;
        self.late += u32::from(missed || render_ms >= budget);

        let samples = self.frames - 2;
        if self.late >= 4 || (samples >= 12 && self.load > samples as f32 * 0.8) {
            let now = (self.pixels, self.elapsed);
            let fell = self.fell.entry(self.index).or_insert(now);
            if self.elapsed - fell.1 >= RETRY_MS || self.pixels < fell.0 {
                *fell = now;
            }
            let kept = self.kept.get(&self.index);
            if kept.is_some_and(|most| *most >= self.pixels) {
                self.kept.remove(&self.index);
            }
            self.ceiling = self.index - 1;
            self.select(self.ceiling);
        } else if samples >= 24 {
            let is_light = self.late <= 1 && self.load < samples as f32 * 0.45;
            if self.index > FILTERS && self.late <= 1 {
                let most = self.kept.entry(self.index).or_default();
                *most = self.pixels.max(*most);
            }
            if is_light && self.index < self.ceiling {
                self.select(self.index + 1);
                return;
            }
            self.count_from(2);
            // One that was too slow here is tried again once its minute is over.
            let next = self.index + 1;
            if is_light
                && self.index == self.ceiling
                && self.upscale
                && self.has_networks
                && next < LEVELS.len()
                && !self.fails(next, self.pixels)
            {
                self.ceiling = next;
            }
        }
    }
}

/// The same cases as in `apps/web/test/video-enhancement.test.ts`.
#[cfg(test)]
mod tests {
    use super::*;

    const HD: u32 = 1280 * 720;
    const SMALL: u32 = 640 * 360;

    fn feed(quality: &mut AutoQuality, count: u32, cost: f32, fps: f32, missed: bool) {
        for _ in 0..count {
            quality.observe(cost, 1_000.0 / fps, missed);
        }
    }

    fn easily(quality: &mut AutoQuality, count: u32) {
        feed(quality, count, 3.0, 30.0, false);
    }

    #[test]
    fn networks_are_only_for_pictures_that_would_be_enlarged() {
        let contain = |size, place, most| needs_upscale(size, place, Fit::Contain, most);
        assert!(contain((1280, 720), (1920, 1080), 8192));
        assert!(!contain((1280, 720), (1920, 720), 8192));
        assert!(!contain((1920, 1080), (3840, 2160), 2048));
        assert!(!contain((2560, 1440), (3840, 2160), 8192));
    }

    #[test]
    fn a_cropped_picture_counts_as_large_as_it_is_drawn() {
        let size = (1280, 720);
        assert!(needs_upscale(size, (960, 1080), Fit::Cover, 8192));
        assert!(!needs_upscale(size, (960, 1080), Fit::Contain, 8192));
        assert!(!needs_upscale(size, (640, 360), Fit::Cover, 8192));
        // Before anything is laid out.
        assert!(!needs_upscale(size, (0, 0), Fit::Cover, 8192));
    }

    #[test]
    fn it_goes_up_one_step_at_a_time() {
        let mut quality = AutoQuality::new(true);
        assert_eq!(quality.level(), Level::Filters);
        for next in [Level::Small, Level::Medium, Level::Large, Level::Large] {
            easily(&mut quality, 26);
            assert_eq!(quality.level(), next);
        }
        feed(&mut quality, 6, 40.0, 30.0, false);
        assert_eq!(quality.level(), Level::Medium);
        easily(&mut quality, 100);
        assert_eq!(quality.level(), Level::Medium);
    }

    #[test]
    fn it_follows_the_rate_and_ignores_the_first_pictures() {
        let mut quality = AutoQuality::new(true);
        feed(&mut quality, 2, 110.0, 30.0, false);
        feed(&mut quality, 24, 11.0, 30.0, false);
        assert_eq!(quality.level(), Level::Small);
        feed(&mut quality, 26, 11.0, 60.0, false);
        assert_eq!(quality.level(), Level::Small);
        feed(&mut quality, 12, 15.0, 60.0, false);
        assert_eq!(quality.level(), Level::Filters);
    }

    #[test]
    fn it_gives_up_when_even_the_filters_are_too_slow() {
        let mut quality = AutoQuality::new(true);
        easily(&mut quality, 26);
        feed(&mut quality, 6, 8.0, 60.0, true);
        assert_eq!(quality.level(), Level::Filters);
        feed(&mut quality, 6, 80.0, 30.0, false);
        assert_eq!(quality.level(), Level::Original);
        quality.resize(SMALL, true);
        assert_eq!(quality.level(), Level::Original);
    }

    #[test]
    fn it_keeps_what_worked_when_the_size_changes() {
        let mut quality = AutoQuality::new(false);
        quality.resize(HD, true);
        assert_eq!(quality.level(), Level::Filters);
        easily(&mut quality, 26 * 4);
        assert_eq!(quality.level(), Level::Large);
        for (pixels, upscale, level) in [
            (SMALL, true, Level::Large),
            (HD, true, Level::Large),
            (HD, false, Level::Filters),
        ] {
            quality.resize(pixels, upscale);
            assert_eq!(quality.level(), level);
        }
    }

    #[test]
    fn what_was_too_slow_is_tried_on_smaller_pictures_and_after_a_minute() {
        let mut quality = AutoQuality::new(false);
        quality.resize(HD, true);
        easily(&mut quality, 26 * 3);
        feed(&mut quality, 6, 40.0, 30.0, false);
        assert_eq!(quality.level(), Level::Medium);
        quality.resize(SMALL, true);
        assert_eq!(quality.level(), Level::Medium);
        easily(&mut quality, 26);
        assert_eq!(quality.level(), Level::Large);
        quality.resize(HD, true);
        assert_eq!(quality.level(), Level::Medium);
        easily(&mut quality, 26 * 20);
        assert_eq!(quality.level(), Level::Medium);
        easily(&mut quality, 30 * 60);
        assert_eq!(quality.level(), Level::Large);
    }

    #[test]
    fn without_networks_or_a_need_for_them_the_filters_stay() {
        let mut without = AutoQuality::new(true);
        easily(&mut without, 26);
        without.filters_only();
        for mut quality in [without, AutoQuality::new(false)] {
            easily(&mut quality, 100);
            assert_eq!(quality.level(), Level::Filters);
        }
    }
}
