//! Lets marks find their place beside others: guide lines, equal gaps, a grid, aligning and spreading.
//!
//! The rules follow those of a drawing program whose code may be used; its licence is in `THIRD-PARTY-NOTICES.md`.

use kurbo::{Point, Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Across,
    Down,
}

impl Axis {
    const BOTH: [Self; 2] = [Self::Across, Self::Down];

    const fn other(self) -> Self {
        match self {
            Self::Across => Self::Down,
            Self::Down => Self::Across,
        }
    }

    fn of(self, point: Point) -> f64 {
        match self {
            Self::Across => point.x,
            Self::Down => point.y,
        }
    }

    fn way(self, length: f64) -> Vec2 {
        match self {
            Self::Across => Vec2::new(length, 0.0),
            Self::Down => Vec2::new(0.0, length),
        }
    }

    fn span(self, rect: Rect) -> Span {
        match self {
            Self::Across => Span(rect.x0, rect.x1),
            Self::Down => Span(rect.y0, rect.y1),
        }
    }
}

/// From where to where something reaches along one axis.
#[derive(Debug, Clone, Copy)]
struct Span(f64, f64);

impl Span {
    fn length(self) -> f64 {
        self.1 - self.0
    }

    fn middle(self) -> f64 {
        f64::midpoint(self.0, self.1)
    }

    fn meets(self, other: Self) -> bool {
        self.0 <= other.1 && other.0 <= self.1
    }

    fn shared(self, other: Self) -> Self {
        Self(self.0.max(other.0), self.1.min(other.1))
    }
}

/// A line that is shown while something stands on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// From top to bottom at this distance from the left.
    Upright(f64),
    /// From left to right at this distance from the top.
    Level(f64),
}

/// How far something is drawn to its place, and the lines it stands on then.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snap {
    pub way: Vec2,
    pub guides: Vec<Guide>,
}

/// The nearest offset found so far. Only a nearer one takes its place.
struct Nearest {
    offset: Option<f64>,
    reach: f64,
}

impl Nearest {
    fn offer(&mut self, offset: f64) {
        if offset.abs() <= self.reach && self.offset.is_none_or(|best| offset.abs() < best.abs()) {
            (self.offset, self.reach) = (Some(offset), offset.abs());
        }
    }
}

/// Two things may be so far apart and still count as standing on one line.
const SAME: f64 = 1e-6;

/// The free room between two others that face each other.
struct Gap {
    before: Span,
    after: Span,
    /// Where both can be seen from the gap.
    shared: Span,
}

impl Gap {
    fn length(&self) -> f64 {
        self.after.0 - self.before.1
    }
}

fn gaps(others: &[Rect], axis: Axis) -> Vec<Gap> {
    let mut sorted = others.to_vec();
    sorted.sort_by(|a, b| axis.span(*a).0.total_cmp(&axis.span(*b).0));
    let mut gaps = Vec::new();
    for (i, first) in sorted.iter().enumerate() {
        for second in &sorted[i + 1..] {
            let (before, after) = (axis.span(*first), axis.span(*second));
            let (a, b) = (axis.other().span(*first), axis.other().span(*second));
            if before.1 < after.0 && a.meets(b) {
                gaps.push(Gap { before, after, shared: a.shared(b) });
            }
        }
    }
    gaps
}

/// The edges and the middle.
fn marks_of(span: Span) -> [f64; 3] {
    [span.0, span.middle(), span.1]
}

/// Finds the place for something that is being moved. `reach` is how near it has to be, in pixels of the picture.
#[must_use]
pub fn snap_moved(moving: Rect, others: &[Rect], reach: f64) -> Snap {
    let mut snap = Snap::default();
    for axis in Axis::BOTH {
        let mine = axis.span(moving);
        let mut nearest = Nearest { offset: None, reach };
        for other in others {
            for (a, b) in marks_of(mine).iter().flat_map(|a| marks_of(axis.span(*other)).map(|b| (*a, b))) {
                nearest.offer(b - a);
            }
        }
        let crossing = axis.other().span(moving);
        for gap in gaps(others, axis).iter().filter(|gap| gap.shared.meets(crossing)) {
            // into the middle of the gap, or as far beside the two as they are from each other
            if gap.length() > mine.length() {
                nearest.offer(f64::midpoint(gap.before.1, gap.after.0) - mine.middle());
            }
            nearest.offer(gap.after.1 + gap.length() - mine.0);
            nearest.offer(gap.before.0 - gap.length() - mine.1);
        }
        snap.way += axis.way(nearest.offset.unwrap_or_default());
    }
    // the lines are looked for at the new place: both directions may have changed
    snap.guides = guides(&marks(moving + snap.way), others);
    snap
}

/// Finds the place for an edge or a corner that is being pulled.
#[must_use]
pub fn snap_point(point: Point, others: &[Rect], reach: f64) -> Snap {
    let mut snap = Snap::default();
    for axis in Axis::BOTH {
        let mut nearest = Nearest { offset: None, reach };
        for place in others.iter().flat_map(|other| marks_of(axis.span(*other))) {
            nearest.offer(place - axis.of(point));
        }
        snap.way += axis.way(nearest.offset.unwrap_or_default());
    }
    snap.guides = guides(&[point + snap.way], others);
    snap
}

fn marks(rect: Rect) -> [Point; 3] {
    [rect.origin(), rect.center(), Point::new(rect.x1, rect.y1)]
}

fn guides(places: &[Point], others: &[Rect]) -> Vec<Guide> {
    let mut guides = Vec::new();
    for axis in Axis::BOTH {
        for place in places.iter().map(|place| axis.of(*place)) {
            let there = others.iter().flat_map(|other| marks_of(axis.span(*other))).any(|at| (at - place).abs() < SAME);
            let guide = if axis == Axis::Across { Guide::Upright(place) } else { Guide::Level(place) };
            if there && !guides.contains(&guide) {
                guides.push(guide);
            }
        }
    }
    guides
}

/// The nearest point of a grid that begins at the upper left corner of the picture.
#[must_use]
pub fn to_grid(point: Point, step: f64) -> Point {
    let step = step.max(1.0);
    Point::new((point.x / step).round() * step, (point.y / step).round() * step)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Edge {
    Start,
    Middle,
    End,
}

/// How far each has to move so that all stand at the same edge or middle of the room they take together.
#[must_use]
pub fn aligned(all: &[Rect], axis: Axis, edge: Edge) -> Vec<Vec2> {
    let Some(whole) = all.iter().copied().reduce(|a, b| a.union(b)) else { return Vec::new() };
    let at = |span: Span| match edge {
        Edge::Start => span.0,
        Edge::Middle => span.middle(),
        Edge::End => span.1,
    };
    all.iter().map(|one| axis.way(at(axis.span(whole)) - at(axis.span(*one)))).collect()
}

/// How far each has to move so that the gaps between all are equal. The outer two stay. When they do not fit side by side, their
/// middles are spread instead.
#[must_use]
pub fn spread(all: &[Rect], axis: Axis) -> Vec<Vec2> {
    let mut ways = vec![Vec2::ZERO; all.len()];
    if all.len() < 3 {
        return ways;
    }
    let spans: Vec<Span> = all.iter().map(|one| axis.span(*one)).collect();
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| spans[*a].middle().total_cmp(&spans[*b].middle()));
    let start = spans.iter().map(|span| span.0).fold(f64::INFINITY, f64::min);
    let end = spans.iter().map(|span| span.1).fold(f64::NEG_INFINITY, f64::max);
    let parts = f64::from(u32::try_from(all.len() - 1).unwrap_or(u32::MAX));
    let step = (end - start - spans.iter().map(|span| span.length()).sum::<f64>()) / parts;
    if step >= 0.0 {
        let mut at = start;
        for i in order {
            ways[i] = axis.way(at - spans[i].0);
            at += spans[i].length() + step;
        }
    } else {
        let (first, last) = (spans[order[0]].middle(), spans[order[order.len() - 1]].middle());
        let mut at = first;
        for i in order {
            ways[i] = axis.way(at - spans[i].middle());
            at += (last - first) / parts;
        }
    }
    ways
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f64, top: f64, width: f64, height: f64) -> Rect {
        Rect::new(left, top, left + width, top + height)
    }

    #[test]
    fn a_moved_mark_finds_the_edge_of_another_and_shows_the_line() {
        let snap = snap_moved(rect(103.0, 300.0, 50.0, 20.0), &[rect(100.0, 10.0, 80.0, 40.0)], 6.0);
        assert_eq!((snap.way, snap.guides), (Vec2::new(-3.0, 0.0), vec![Guide::Upright(100.0)]));
        // too far away: nothing happens
        assert_eq!(snap_moved(rect(120.0, 300.0, 50.0, 20.0), &[rect(400.0, 10.0, 80.0, 40.0)], 6.0), Snap::default());
    }

    #[test]
    fn both_directions_are_found_at_once() {
        let snap = snap_moved(rect(98.0, 53.0, 80.0, 40.0), &[rect(100.0, 50.0, 80.0, 40.0)], 6.0);
        assert_eq!(snap.way, Vec2::new(2.0, -3.0));
        assert_eq!(snap.guides.len(), 6, "all edges and both middles are the same: {:?}", snap.guides);
    }

    #[test]
    fn a_mark_finds_the_middle_of_a_gap_and_the_same_gap_beside_it() {
        let others = [rect(0.0, 0.0, 40.0, 40.0), rect(140.0, 0.0, 40.0, 40.0)];
        // the gap is 100 wide and begins at 40; its middle is at 90
        let into = snap_moved(rect(77.0, 11.0, 30.0, 10.0), &others, 4.0);
        assert!((into.way.x - -2.0).abs() < 1e-9, "{into:?}");
        let beside = snap_moved(rect(283.0, 11.0, 30.0, 10.0), &others, 4.0);
        assert!((beside.way.x - -3.0).abs() < 1e-9, "{beside:?}");
    }

    #[test]
    fn a_pulled_corner_finds_its_place() {
        let snap = snap_point(Point::new(178.0, 52.0), &[rect(100.0, 10.0, 80.0, 40.0)], 4.0);
        assert_eq!(snap.way, Vec2::new(2.0, -2.0));
        assert_eq!(snap.guides, [Guide::Upright(180.0), Guide::Level(50.0)]);
    }

    #[test]
    fn the_grid_begins_at_the_corner_of_the_picture() {
        assert_eq!(to_grid(Point::new(23.0, 9.0), 16.0), Point::new(16.0, 16.0));
        assert_eq!(to_grid(Point::new(-3.0, 41.0), 16.0), Point::new(0.0, 48.0));
    }

    #[test]
    fn marks_are_aligned_to_the_room_they_take_together() {
        let all = [rect(10.0, 0.0, 20.0, 10.0), rect(50.0, 30.0, 40.0, 10.0)];
        assert_eq!(aligned(&all, Axis::Across, Edge::Start), [Vec2::ZERO, Vec2::new(-40.0, 0.0)]);
        assert_eq!(aligned(&all, Axis::Across, Edge::End), [Vec2::new(60.0, 0.0), Vec2::ZERO]);
        assert_eq!(aligned(&all, Axis::Across, Edge::Middle), [Vec2::new(30.0, 0.0), Vec2::new(-20.0, 0.0)]);
        assert_eq!(aligned(&[], Axis::Down, Edge::Start), []);
    }

    #[test]
    fn marks_are_spread_with_equal_gaps_also_when_there_is_no_room() {
        let all = [rect(0.0, 0.0, 10.0, 10.0), rect(90.0, 0.0, 10.0, 10.0), rect(12.0, 0.0, 20.0, 10.0)];
        // 100 wide, 40 of it taken: two gaps of 30
        assert_eq!(spread(&all, Axis::Across), [Vec2::ZERO, Vec2::ZERO, Vec2::new(28.0, 0.0)]);
        let tight = [rect(0.0, 0.0, 60.0, 10.0), rect(10.0, 0.0, 60.0, 10.0), rect(40.0, 0.0, 60.0, 10.0)];
        assert_eq!(spread(&tight, Axis::Across), [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::ZERO]);
    }
}
