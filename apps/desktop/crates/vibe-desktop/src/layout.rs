//! What goes where in a call: the rules of `apps/web/lib/call-layout.ts`, so that a call looks
//! the same in both apps, and where on this window that is. Nothing here draws anything.
//!
//! The stage has a main place, an optional strip of small tiles beside it, and an optional tile
//! that floats over the main place.

use serde::{Deserialize, Serialize};
use vibe_protocol::ParticipantId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrangement {
    /// Whatever fits what is on.
    #[default]
    Auto,
    /// One person, or what is shared, large.
    Spotlight,
    /// Everybody the same.
    Grid,
}

/// Where the small tiles are, seen from the main place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strip {
    #[default]
    Right,
    Left,
    Top,
    Bottom,
    Hidden,
}

impl Strip {
    /// A column of tiles, as opposed to a row.
    pub fn is_column(self) -> bool {
        matches!(self, Self::Right | Self::Left)
    }
}

/// How people see themselves. The others always see them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelfView {
    #[default]
    Floating,
    /// Like everybody else.
    Tile,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    fn new(top: bool, left: bool) -> Self {
        match (top, left) {
            (true, true) => Self::TopLeft,
            (true, false) => Self::TopRight,
            (false, true) => Self::BottomLeft,
            (false, false) => Self::BottomRight,
        }
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    /// The nearest one to a point in a place of this size.
    pub fn nearest((x, y): (f32, f32), (width, height): (f32, f32)) -> Self {
        Self::new(y < height / 2.0, x < width / 2.0)
    }

    /// One step in the direction of an arrow key.
    #[must_use]
    pub fn moved(self, key: &str) -> Self {
        match key {
            "up" => Self::new(true, self.is_left()),
            "down" => Self::new(false, self.is_left()),
            "left" => Self::new(self.is_top(), true),
            "right" => Self::new(self.is_top(), false),
            _ => self,
        }
    }
}

/// Something that can be on the stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// What the room watches.
    Content,
    Person(ParticipantId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Main {
    One(Item),
    Grid(Vec<Item>),
    Empty,
}

#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    pub me: &'a ParticipantId,
    /// Everybody in the call in the order they joined, this person too.
    pub members: &'a [ParticipantId],
    /// There is something to watch.
    pub content: bool,
    pub arrangement: Arrangement,
    /// What somebody wants to have large, for as long as it is there.
    pub pinned: Option<&'a Item>,
    pub self_view: SelfView,
    /// Who spoke last, other than this person.
    pub speaker: Option<&'a ParticipantId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub main: Main,
    /// What is watched, the others in the order they joined, this person.
    pub strip: Vec<Item>,
    pub floating: Option<ParticipantId>,
}

impl Scene<'_> {
    /// Whether what is pinned is still there.
    pub fn is_pinned(&self) -> bool {
        match self.pinned {
            None => false,
            Some(Item::Content) => self.content,
            Some(Item::Person(id)) => self.members.contains(id),
        }
    }

    /// 1. What is pinned is large.
    /// 2. Otherwise everybody is the same in a grid, and with three or more who watch nothing.
    /// 3. Otherwise what the room watches is large.
    /// 4. Otherwise whoever spoke last, or the first of the others, or this person alone.
    ///
    /// This person floats over somebody large. When they are the large one of two, the other one
    /// floats.
    pub fn layout(&self) -> Layout {
        let others: Vec<_> = self.members.iter().filter(|id| *id != self.me).collect();
        let show_me = self.self_view != SelfView::Hidden && self.members.contains(self.me);
        let mut everything = Vec::new();
        everything.extend(self.content.then_some(Item::Content));
        everything.extend(others.iter().map(|id| Item::Person((*id).clone())));
        everything.extend(show_me.then(|| Item::Person(self.me.clone())));

        let mut main = self.pinned.filter(|_| self.is_pinned()).cloned();
        if main.is_none() {
            let grid = match self.arrangement {
                Arrangement::Grid => true,
                Arrangement::Auto => !self.content && others.len() >= 2,
                Arrangement::Spotlight => false,
            };
            if grid {
                return Layout {
                    main: if everything.is_empty() {
                        Main::Empty
                    } else {
                        Main::Grid(everything)
                    },
                    strip: Vec::new(),
                    floating: None,
                };
            }
            let speaker = self.speaker.filter(|id| others.contains(id));
            main = if self.content {
                Some(Item::Content)
            } else if let Some(person) = speaker.or(others.first().copied()) {
                Some(Item::Person(person.clone()))
            } else {
                show_me.then(|| Item::Person(self.me.clone()))
            };
        }
        let Some(main) = main else {
            return Layout {
                main: Main::Empty,
                strip: Vec::new(),
                floating: None,
            };
        };
        let floating = match &main {
            Item::Person(_) if self.self_view != SelfView::Floating => None,
            Item::Person(id) if id != self.me => Some(self.me.clone()),
            Item::Person(_) if others.len() == 1 => Some(others[0].clone()),
            _ => None,
        };
        let is_floating =
            |item: &Item| matches!(item, Item::Person(id) if Some(id) == floating.as_ref());
        everything.retain(|item| *item != main && !is_floating(item));
        Layout {
            main: Main::One(main),
            strip: everything,
            floating,
        }
    }

    /// What a click on a small tile should pin. Nothing when it would be large without a pin:
    /// then the stage goes back to choosing by itself.
    pub fn pin_for(&self, item: &Item) -> Option<Item> {
        let without = Scene {
            pinned: None,
            ..*self
        };
        (without.layout().main != Main::One(item.clone())).then(|| item.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tiles {
    pub columns: usize,
    pub width: f32,
    pub height: f32,
}

const WIDE: f32 = 16.0 / 9.0;

/// The columns that make this many tiles as large as possible.
pub fn grid(count: usize, (width, height): (f32, f32), gap: f32) -> Tiles {
    let mut best = Tiles {
        columns: 1,
        width: 0.0,
        height: 0.0,
    };
    if width <= 0.0 || height <= 0.0 {
        return best;
    }
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let across = (width - gap * (columns - 1) as f32) / columns as f32;
        let down = (height - gap * (rows - 1) as f32) / rows as f32;
        let tile = across.min(down * WIDE).floor();
        if tile > best.width {
            best = Tiles {
                columns,
                width: tile,
                height: (tile / WIDE).floor(),
            };
        }
    }
    best
}

/// The same columns, with tiles that cover the whole place. Cameras are cropped to fit.
pub fn full_grid(count: usize, (width, height): (f32, f32), gap: f32) -> Tiles {
    let Tiles { columns, .. } = grid(count, (width, height), gap);
    if count == 0 || width <= 0.0 || height <= 0.0 {
        return Tiles {
            columns,
            width: 0.0,
            height: 0.0,
        };
    }
    let rows = count.div_ceil(columns);
    Tiles {
        columns,
        width: ((width - gap * (columns - 1) as f32) / columns as f32).floor(),
        height: ((height - gap * (rows - 1) as f32) / rows as f32).floor(),
    }
}

/// Smallest, largest, and at first. The width of a column, and the height of a row.
pub const COLUMN: (f32, f32, f32) = (120.0, 480.0, 224.0);
pub const ROW: (f32, f32, f32) = (72.0, 320.0, 120.0);

fn limits(strip: Strip) -> (f32, f32, f32) {
    if strip.is_column() { COLUMN } else { ROW }
}

/// Within its limits, and at most half of the `space` that there is.
pub fn strip_size(size: f32, strip: Strip, space: f32) -> f32 {
    let (least, most, _) = limits(strip);
    let most = if space > 0.0 {
        (space / 2.0).floor().min(most).max(least)
    } else {
        most
    };
    size.clamp(least, most).round()
}

/// Nobody is followed before they have been large for this long, in milliseconds: otherwise two
/// people who talk at once would take turns all the time.
pub const PATIENCE: u64 = 1_500;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Speaker {
    pub id: Option<ParticipantId>,
    pub since: u64,
}

impl Speaker {
    /// Who the spotlight follows after hearing these. Silence changes nothing, and nobody
    /// follows themselves.
    #[must_use]
    pub fn next(&self, speaking: &[ParticipantId], me: &ParticipantId, now: u64) -> Self {
        let mut others = speaking.iter().filter(|id| *id != me);
        let Some(first) = others.next() else {
            return self.clone();
        };
        let goes_on = self.id.as_ref().is_some_and(|id| speaking.contains(id));
        let recent = self.id.is_some() && now.saturating_sub(self.since) < PATIENCE;
        if goes_on || recent {
            return self.clone();
        }
        Self {
            id: Some(first.clone()),
            since: now,
        }
    }
}

// --- On this window --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub fn right(self) -> f32 {
        self.left + self.width
    }

    pub fn bottom(self) -> f32 {
        self.top + self.height
    }

    pub fn size(self) -> (f32, f32) {
        (self.width, self.height)
    }

    fn between(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        }
    }
}

/// What is in the main place decides how much of the window it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A film: up to the edges, below the bars, which go away while it runs.
    Film,
    /// Words and buttons, or cameras: between the bars.
    Calm,
    /// Cameras that fill a whole screen. The strip is over them.
    Everything,
}

/// The room's window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub width: f32,
    pub height: f32,
    /// What the bars cover.
    pub above: f32,
    pub below: f32,
    /// What a panel covers that stands over the right side.
    pub covered: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub main: Area,
    pub strip: Option<Area>,
    /// Between the strip and the main place, to change the size of the strip.
    pub divider: Option<Area>,
    /// Where a tile can float.
    pub floating: Area,
}

/// To the edges of the window, and what floats keeps the same distance.
pub const MARGIN: f32 = 12.0;
/// Also the width of the divider.
pub const GAP: f32 = 8.0;

impl Room {
    /// A column of tiles would leave too little for the main place.
    pub fn strip(self, wish: Strip) -> Strip {
        const NARROW: f32 = 768.0;
        if wish.is_column() && self.width < NARROW {
            Strip::Bottom
        } else {
            wish
        }
    }

    /// Between the bars.
    pub fn clear(self) -> Area {
        Area::between(
            MARGIN,
            self.above,
            self.width - MARGIN,
            self.height - self.below,
        )
    }

    /// What the strip can take at most is half of this.
    pub fn space(self, strip: Strip) -> f32 {
        let clear = self.clear();
        if strip.is_column() {
            clear.width
        } else {
            clear.height
        }
    }

    /// `strip`: which side, and how wide or high. `None` without one.
    pub fn plan(self, kind: Kind, strip: Option<(Strip, f32)>) -> Plan {
        let clear = self.clear();
        // Nothing small goes under a panel, as long as there is place beside it.
        let free = Area::between(
            clear.left,
            clear.top,
            if clear.width - self.covered > COLUMN.2 {
                clear.right() - self.covered
            } else {
                clear.right()
            },
            clear.bottom(),
        );
        let whole = Area::between(0.0, 0.0, self.width, self.height);
        let main = match kind {
            Kind::Film | Kind::Everything => whole,
            Kind::Calm => clear,
        };
        let (Area { left, top, .. }, right, bottom) = (free, free.right(), free.bottom());
        // The strip, the divider beside it, and where the main place and what floats begin.
        let (strip, divider, beside, inside) = match strip {
            Some((Strip::Right, size)) => {
                let at = right - size;
                let edge = at - GAP;
                (
                    Area::between(at, top, right, bottom),
                    Area::between(edge, top, at, bottom),
                    Area::between(main.left, main.top, edge, main.bottom()),
                    Area::between(left, top, edge, bottom),
                )
            }
            Some((Strip::Left, size)) => {
                let at = left + size;
                let edge = at + GAP;
                (
                    Area::between(left, top, at, bottom),
                    Area::between(at, top, edge, bottom),
                    Area::between(edge, main.top, main.right(), main.bottom()),
                    Area::between(edge, top, right, bottom),
                )
            }
            Some((Strip::Top, size)) => {
                let at = top + size;
                let edge = at + GAP;
                (
                    Area::between(left, top, right, at),
                    Area::between(left, at, right, edge),
                    Area::between(main.left, edge, main.right(), main.bottom()),
                    Area::between(left, edge, right, bottom),
                )
            }
            Some((Strip::Bottom, size)) => {
                let at = bottom - size;
                let edge = at - GAP;
                (
                    Area::between(left, at, right, bottom),
                    Area::between(left, edge, right, at),
                    Area::between(main.left, main.top, main.right(), edge),
                    Area::between(left, top, right, edge),
                )
            }
            Some((Strip::Hidden, _)) | None => {
                return Plan {
                    main,
                    strip: None,
                    divider: None,
                    floating: free,
                };
            }
        };
        Plan {
            main: if kind == Kind::Everything {
                main
            } else {
                beside
            },
            strip: Some(strip),
            divider: Some(divider),
            floating: inside,
        }
    }
}

/// How large a tile is that floats here.
pub fn floating_size(area: Area) -> (f32, f32) {
    let width = (area.width * 0.24).clamp(112.0, 288.0).floor();
    (width, (width / WIDE).floor())
}

/// How large the strip becomes when its divider is moved this far.
pub fn dragged(strip: Strip, size: f32, (x, y): (f32, f32)) -> f32 {
    match strip {
        Strip::Right => size - x,
        Strip::Left => size + x,
        Strip::Top => size + y,
        Strip::Bottom | Strip::Hidden => size - y,
    }
}

/// How much an arrow key changes the size: the divider moves where the arrow points.
pub fn nudged(strip: Strip, key: &str) -> Option<f32> {
    const STEP: f32 = 16.0;
    let grows = match (strip, key) {
        (Strip::Right, "left") | (Strip::Left, "right") => true,
        (Strip::Top, "down") | (Strip::Bottom, "up") => true,
        (Strip::Right, "right") | (Strip::Left, "left") => false,
        (Strip::Top, "up") | (Strip::Bottom, "down") => false,
        _ => return None,
    };
    Some(if grows { STEP } else { -STEP })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> ParticipantId {
        ParticipantId::parse(&format!("{name:-<16}")).expect("an id")
    }

    fn person(name: &str) -> Item {
        Item::Person(id(name))
    }

    /// A call between "me" and the others, and what of it is different.
    struct Call {
        me: ParticipantId,
        members: Vec<ParticipantId>,
        content: bool,
        arrangement: Arrangement,
        pinned: Option<Item>,
        self_view: SelfView,
        speaker: Option<ParticipantId>,
    }

    fn call(members: &[&str]) -> Call {
        Call {
            me: id("me"),
            members: members.iter().map(|name| id(name)).collect(),
            content: false,
            arrangement: Arrangement::Auto,
            pinned: None,
            self_view: SelfView::Floating,
            speaker: None,
        }
    }

    impl Call {
        fn scene(&self) -> Scene<'_> {
            Scene {
                me: &self.me,
                members: &self.members,
                content: self.content,
                arrangement: self.arrangement,
                pinned: self.pinned.as_ref(),
                self_view: self.self_view,
                speaker: self.speaker.as_ref(),
            }
        }

        fn layout(&self) -> Layout {
            self.scene().layout()
        }
    }

    fn layout(main: Item, strip: &[Item], floating: Option<&str>) -> Layout {
        Layout {
            main: Main::One(main),
            strip: strip.to_vec(),
            floating: floating.map(id),
        }
    }

    // --- The fixtures of apps/web/test/call-layout.test.ts ------------------------------------------

    #[test]
    fn of_two_the_other_one_is_large_and_oneself_floats() {
        let two = call(&["me", "ann"]);
        assert_eq!(two.layout(), layout(person("ann"), &[], Some("me")));
        let swapped = Call {
            pinned: Some(person("me")),
            ..two
        };
        assert_eq!(swapped.layout(), layout(person("me"), &[], Some("ann")));
    }

    #[test]
    fn alone_one_sees_oneself() {
        let alone = call(&["me"]);
        assert_eq!(alone.layout(), layout(person("me"), &[], None));
        let hidden = Call {
            self_view: SelfView::Hidden,
            ..alone
        };
        assert_eq!(hidden.layout().main, Main::Empty);
    }

    #[test]
    fn oneself_can_be_a_tile_or_nowhere() {
        for (self_view, strip) in [
            (SelfView::Tile, vec![person("me")]),
            (SelfView::Hidden, vec![]),
        ] {
            let two = Call {
                self_view,
                ..call(&["me", "ann"])
            };
            assert_eq!(two.layout(), layout(person("ann"), &strip, None));
        }
    }

    #[test]
    fn three_are_a_grid() {
        let three = call(&["ann", "me", "bob"]).layout();
        let everybody = vec![person("ann"), person("bob"), person("me")];
        assert_eq!(three.main, Main::Grid(everybody));
        assert_eq!(three.floating, None);
    }

    #[test]
    fn the_spotlight_follows_whoever_speaks() {
        let mut three = Call {
            arrangement: Arrangement::Spotlight,
            ..call(&["me", "ann", "bob"])
        };
        assert_eq!(
            three.layout(),
            layout(person("ann"), &[person("bob")], Some("me"))
        );
        three.speaker = Some(id("bob"));
        assert_eq!(three.layout().main, Main::One(person("bob")));
        three.speaker = Some(id("gone"));
        assert_eq!(three.layout().main, Main::One(person("ann")));
    }

    #[test]
    fn what_is_watched_is_large_with_everybody_beside_it() {
        let mut three = Call {
            content: true,
            ..call(&["ann", "me", "bob"])
        };
        let beside = [person("ann"), person("bob"), person("me")];
        assert_eq!(three.layout(), layout(Item::Content, &beside, None));
        three.arrangement = Arrangement::Spotlight;
        assert_eq!(three.layout().main, Main::One(Item::Content));
        let two = Call {
            content: true,
            arrangement: Arrangement::Grid,
            ..call(&["me", "ann"])
        };
        let all = vec![Item::Content, person("ann"), person("me")];
        assert_eq!(two.layout().main, Main::Grid(all));
    }

    #[test]
    fn a_pinned_person_is_large_beside_what_is_watched() {
        let mut two = Call {
            content: true,
            pinned: Some(person("ann")),
            ..call(&["me", "ann"])
        };
        assert_eq!(
            two.layout(),
            layout(person("ann"), &[Item::Content], Some("me"))
        );
        two.arrangement = Arrangement::Grid;
        assert_eq!(two.layout().strip, [Item::Content]);
    }

    #[test]
    fn a_pin_counts_only_while_there_is_something_to_it() {
        for pinned in [Item::Content, person("left")] {
            let two = Call {
                pinned: Some(pinned),
                ..call(&["me", "ann"])
            };
            assert!(!two.scene().is_pinned());
            assert_eq!(two.layout().main, Main::One(person("ann")));
        }
    }

    #[test]
    fn nobody_floats_over_oneself_with_more_than_two() {
        let three = Call {
            pinned: Some(person("me")),
            ..call(&["me", "ann", "bob"])
        };
        let beside = [person("ann"), person("bob")];
        assert_eq!(three.layout(), layout(person("me"), &beside, None));
    }

    #[test]
    fn a_click_pins_only_what_would_be_small() {
        let mut two = call(&["me", "ann"]);
        assert_eq!(two.scene().pin_for(&person("me")), Some(person("me")));
        two.pinned = Some(person("me"));
        assert_eq!(two.scene().pin_for(&person("ann")), None);
        two.pinned = Some(person("ann"));
        two.content = true;
        assert_eq!(two.scene().pin_for(&Item::Content), None);
    }

    #[test]
    fn a_grid_makes_its_tiles_as_large_as_it_can() {
        for (count, size, columns) in [
            (2, (1600.0, 600.0), 2),
            (2, (400.0, 800.0), 1),
            (4, (1600.0, 900.0), 2),
        ] {
            assert_eq!(grid(count, size, 8.0).columns, columns);
        }
        let one = Tiles {
            columns: 1,
            width: 1600.0,
            height: 900.0,
        };
        assert_eq!(grid(1, (1600.0, 900.0), 8.0), one);
        assert_eq!(grid(3, (0.0, 0.0), 8.0).width, 0.0);
    }

    #[test]
    fn a_full_grid_covers_everything() {
        for (count, size, tiles) in [
            (1, (1440.0, 900.0), (1, 1440.0, 900.0)),
            (2, (1280.0, 720.0), (2, 639.0, 720.0)),
            (3, (1440.0, 900.0), (2, 719.0, 449.0)),
        ] {
            let Tiles {
                columns,
                width,
                height,
            } = full_grid(count, size, 2.0);
            assert_eq!((columns, width, height), tiles);
        }
        for (count, size) in [(0, (1440.0, 900.0)), (2, (0.0, 0.0))] {
            assert_eq!(full_grid(count, size, 8.0).width, 0.0);
        }
    }

    #[test]
    fn corners_are_found_and_changed() {
        let size = (100.0, 100.0);
        assert_eq!(Corner::nearest((10.0, 10.0), size), Corner::TopLeft);
        assert_eq!(Corner::nearest((90.0, 80.0), size), Corner::BottomRight);
        assert_eq!(Corner::BottomRight.moved("up"), Corner::TopRight);
        assert_eq!(Corner::TopRight.moved("left"), Corner::TopLeft);
        assert_eq!(Corner::TopLeft.moved("enter"), Corner::TopLeft);
    }

    #[test]
    fn the_strip_keeps_to_its_limits_and_to_half_the_stage() {
        assert_eq!(strip_size(10.0, Strip::Right, 1200.0), 120.0);
        assert_eq!(strip_size(900.0, Strip::Right, 1200.0), 480.0);
        assert_eq!(strip_size(400.0, Strip::Right, 600.0), 300.0);
        assert_eq!(strip_size(100.0, Strip::Bottom, 0.0), 100.0);
    }

    #[test]
    fn the_spotlight_is_patient() {
        let me = id("me");
        let none = Speaker::default();
        let on = |name: &str, since| Speaker {
            id: Some(id(name)),
            since,
        };
        assert_eq!(none.next(&[id("me"), id("ann")], &me, 10), on("ann", 10));
        assert_eq!(none.next(&[id("me")], &me, 10), none);
        assert_eq!(on("ann", 0).next(&[], &me, 60_000), on("ann", 0));
        let ann = on("ann", 1_000);
        let bob = [id("bob")];
        assert_eq!(ann.next(&bob, &me, 1_000 + PATIENCE - 1), ann);
        let later = 1_000 + PATIENCE;
        assert_eq!(ann.next(&bob, &me, later), on("bob", later));
        assert_eq!(ann.next(&[id("ann"), id("bob")], &me, 99_999), ann);
    }

    // --- On this window -------------------------------------------------------------------------------

    const ROOM: Room = Room {
        width: 1180.0,
        height: 760.0,
        above: 84.0,
        below: 92.0,
        covered: 0.0,
    };

    fn overlap(one: Area, other: Area) -> bool {
        one.left < other.right()
            && other.left < one.right()
            && one.top < other.bottom()
            && other.top < one.bottom()
    }

    #[test]
    fn nothing_covers_anything_else_wherever_the_strip_is() {
        for room in [
            ROOM,
            Room {
                width: 700.0,
                height: 520.0,
                covered: 332.0,
                ..ROOM
            },
        ] {
            for side in [Strip::Right, Strip::Left, Strip::Top, Strip::Bottom] {
                for kind in [Kind::Film, Kind::Calm, Kind::Everything] {
                    let size = strip_size(300.0, side, room.space(side));
                    let plan = room.plan(kind, Some((side, size)));
                    let strip = plan.strip.expect("a strip");
                    let divider = plan.divider.expect("a divider");
                    let what = format!("{room:?} {side:?} {kind:?}");
                    let shown = if side.is_column() {
                        strip.width
                    } else {
                        strip.height
                    };
                    assert_eq!(shown, size, "{what}");
                    assert!(!overlap(strip, divider), "{what}");
                    assert!(!overlap(strip, plan.floating), "{what}");
                    assert!(strip.top >= room.above, "{what}");
                    assert!(strip.bottom() <= room.height - room.below, "{what}");
                    assert!(plan.main.width > 0.0 && plan.main.height > 0.0, "{what}");
                    if kind == Kind::Everything {
                        assert_eq!(plan.main.size(), (room.width, room.height));
                    } else {
                        assert!(!overlap(strip, plan.main), "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_film_goes_below_the_bars_and_words_do_not() {
        let film = ROOM.plan(Kind::Film, None).main;
        assert_eq!(film.size(), (1180.0, 760.0));
        let words = ROOM.plan(Kind::Calm, None).main;
        assert_eq!((words.top, words.bottom()), (84.0, 760.0 - 92.0));
    }

    #[test]
    fn a_narrow_window_has_no_column() {
        let narrow = Room {
            width: 700.0,
            ..ROOM
        };
        assert_eq!(narrow.strip(Strip::Right), Strip::Bottom);
        assert_eq!(narrow.strip(Strip::Top), Strip::Top);
        assert_eq!(narrow.strip(Strip::Hidden), Strip::Hidden);
        assert_eq!(ROOM.strip(Strip::Left), Strip::Left);
    }

    #[test]
    fn the_divider_follows_the_mouse_and_the_arrows() {
        for (side, bigger) in [
            (Strip::Right, "left"),
            (Strip::Left, "right"),
            (Strip::Top, "down"),
            (Strip::Bottom, "up"),
        ] {
            let way = match bigger {
                "left" => (-40.0, 7.0),
                "right" => (40.0, 7.0),
                "down" => (7.0, 40.0),
                _ => (7.0, -40.0),
            };
            assert_eq!(dragged(side, 200.0, way), 240.0, "{side:?}");
            assert_eq!(nudged(side, bigger), Some(16.0));
            assert_eq!(nudged(side, "enter"), None);
        }
    }
}
