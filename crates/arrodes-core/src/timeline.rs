//! The timeline as it is seen and pulled: which piece of the video it shows, what a drag catches on, and marks that stand close
//! together. Times are milliseconds of the finished video.

use std::ops::Range;

/// How near something is seen at most, as a multiple of the whole video.
pub const CLOSEST: f64 = 40.0;

/// Where something that is dragged stands, and whether it is held there by what is near.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caught {
    pub at: u64,
    pub caught: bool,
}

/// The nearest of `near` when it is at most `reach` away, else the place itself. `reach` comes from pixels of the screen, so a
/// closer look makes it finer. Without a reach nothing is caught.
#[must_use]
pub fn catch(at: u64, near: &[u64], reach: u64) -> Caught {
    let nearest = near.iter().copied().min_by_key(|other| other.abs_diff(at));
    let nearest = nearest.filter(|other| reach > 0 && other.abs_diff(at) <= reach);
    Caught { at: nearest.unwrap_or(at), caught: nearest.is_some() }
}

/// What of a block is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    Start,
    End,
    Whole,
}

/// How far a block may go, and how short it may become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub from: u64,
    pub to: u64,
    pub least: u64,
}

/// A block after a drag to `wanted`, and the end that is held or moved, for the line through all rows. Of a whole block that end
/// is caught which is nearer to something, and its length stays.
#[must_use]
pub fn drag(grip: Grip, wanted: (u64, u64), near: &[u64], reach: u64, room: Room) -> ((u64, u64), Caught) {
    let (from, to) = wanted;
    match grip {
        Grip::Start => {
            let held = catch(from, near, reach);
            let at = held.at.max(room.from).min(to.saturating_sub(room.least).max(room.from));
            ((at, to), Caught { at, caught: held.caught && at == held.at })
        }
        Grip::End => {
            let held = catch(to, near, reach);
            let at = held.at.min(room.to).max((from + room.least).min(room.to));
            ((from, at), Caught { at, caught: held.caught && at == held.at })
        }
        Grip::Whole => {
            let length = to.saturating_sub(from);
            let (start, end) = (catch(from, near, reach), catch(to, near, reach));
            let by_end = end.caught && (!start.caught || end.at.abs_diff(to) < start.at.abs_diff(from));
            let wanted = if by_end { end.at.saturating_sub(length) } else { start.at };
            let at = wanted.min(room.to.saturating_sub(length)).max(room.from);
            let caught = at == wanted && (start.caught || end.caught);
            ((at, at + length), Caught { at: if by_end { at + length } else { at }, caught })
        }
    }
}

/// A moment so many pictures further on, or back. Whole pictures are counted, so going there and back ends where it began.
#[must_use]
pub fn step(at: u64, pictures: i64, fps: u32, length: u64) -> u64 {
    let fps = u64::from(fps.max(1));
    let picture = (at * fps + 500) / 1000;
    let picture = picture.saturating_add_signed(pictures);
    ((picture * 1000 + fps / 2) / fps).min(length)
}

/// The piece of the video the timeline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sight {
    pub from: u64,
    pub span: u64,
    /// How much later the video begins on the timeline while its start is cut off: the end that is pulled goes with the hand, and
    /// everything behind it stands still. It closes up once it is let go.
    pub lead: u64,
}

impl Sight {
    #[must_use]
    pub fn whole(length: u64) -> Self {
        Self { from: 0, span: length.max(1), lead: 0 }
    }

    /// How near it is: 1 shows the whole video.
    #[must_use]
    #[allow(clippy::cast_precision_loss, reason = "milliseconds of a video")]
    pub fn closeness(self, length: u64) -> f64 {
        length.max(1) as f64 / self.span.max(1) as f64
    }

    /// Nearer or farther. What stands at `around` stays where it is on the screen.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds of a video"
    )]
    pub fn closer(self, closeness: f64, around: u64, length: u64) -> Self {
        let length = length.max(1);
        let span = ((length as f64 / closeness.clamp(1.0, CLOSEST)).round() as u64).clamp(1, length);
        let around = around.clamp(self.from, self.from + self.span);
        let share = (around - self.from) as f64 / self.span.max(1) as f64;
        let from = around.saturating_sub((share * span as f64).round() as u64);
        Self { from, span, lead: 0 }.inside(length)
    }

    /// Shows an earlier or later piece.
    #[must_use]
    pub fn moved(self, by: i64, length: u64) -> Self {
        Self { from: self.from.saturating_add_signed(by), ..self }.inside(length)
    }

    /// Goes along with a moment that has left it: that moment is then a little behind its beginning.
    #[must_use]
    pub fn follow(self, at: u64, length: u64) -> Self {
        if (self.from..=self.from + self.span).contains(&at) {
            return self;
        }
        Self { from: at.saturating_sub(self.span / 10), ..self }.inside(length)
    }

    /// After the video has become shorter or longer.
    #[must_use]
    pub fn inside(self, length: u64) -> Self {
        let span = self.span.clamp(1, length.max(1));
        Self { from: self.from.saturating_sub(self.lead).min(length.max(1) - span), span, lead: 0 }
    }

    /// The first and the last moment of the video that are seen.
    #[must_use]
    pub fn stretch(self) -> (u64, u64) {
        (self.from.saturating_sub(self.lead), (self.from + self.span).saturating_sub(self.lead))
    }

    /// The place of a moment, from 0 at the left to 1 at the right; beyond them for one that is not seen.
    #[must_use]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "a share of the timeline")]
    pub fn place(self, at: u64) -> f32 {
        ((at as f64 + self.lead as f64 - self.from as f64) / self.span.max(1) as f64) as f32
    }

    /// The moment at a place.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds of a video"
    )]
    pub fn moment(self, place: f32) -> u64 {
        let at = self.from + (f64::from(place.clamp(0.0, 1.0)) * self.span as f64).round() as u64;
        at.saturating_sub(self.lead)
    }

    /// Where a block begins and ends, as two places; `None` when nothing of it is seen. One that goes on beyond the timeline has
    /// its end there, so that nobody takes the edge of the window for it.
    #[must_use]
    pub fn seen(self, (from, to): (u64, u64)) -> Option<(f32, f32)> {
        let (begin, end) = self.stretch();
        (from < end && to > begin).then(|| (self.place(from), self.place(to)))
    }
}

/// Marks that stand closer together than `gap`, as ranges of `marks`, which are in their order. Each range is shown as one flag.
#[must_use]
pub fn stacks(marks: &[u64], gap: u64) -> Vec<Range<usize>> {
    let mut stacks: Vec<Range<usize>> = Vec::new();
    for (i, at) in marks.iter().enumerate() {
        match stacks.last_mut() {
            Some(last) if at.saturating_sub(marks[i - 1]) < gap => last.end = i + 1,
            _ => stacks.push(i..i + 1),
        }
    }
    stacks
}

/// How near one has to look for the closest two of these marks to stand `share` of the timeline apart. `None` when they are at the
/// same moment, or there is only one.
#[must_use]
#[allow(clippy::cast_precision_loss, reason = "milliseconds of a video")]
pub fn parting(marks: &[u64], share: f64, length: u64) -> Option<f64> {
    let gap = marks.windows(2).map(|two| two[1].saturating_sub(two[0])).filter(|gap| *gap > 0).min()?;
    Some((share * length as f64 / gap as f64).clamp(1.0, CLOSEST))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room { from: 0, to: 10_000, least: 200 };

    #[test]
    fn it_catches_on_the_nearest_and_only_when_it_is_near() {
        assert_eq!(catch(1040, &[900, 1000, 1100], 50), Caught { at: 1000, caught: true });
        assert_eq!(catch(1200, &[900, 1000, 1100], 50), Caught { at: 1200, caught: false });
        assert_eq!(catch(1000, &[1000], 0), Caught { at: 1000, caught: false }, "held freely");
        assert_eq!(catch(5, &[], 50), Caught { at: 5, caught: false });
    }

    #[test]
    fn an_end_catches_and_never_passes_the_other_one_or_its_room() {
        assert_eq!(drag(Grip::End, (1000, 2030), &[2000], 50, ROOM).0, (1000, 2000));
        assert_eq!(drag(Grip::Start, (2990, 3000), &[], 50, ROOM).0, (2800, 3000));
        let (span, held) = drag(Grip::End, (1000, 1010), &[1000], 50, ROOM);
        assert_eq!((span, held.caught), ((1000, 1200), false), "too short to stay where it was caught");
        assert_eq!(drag(Grip::End, (9000, 12_000), &[], 0, ROOM).0, (9000, 10_000));
    }

    #[test]
    fn a_whole_block_keeps_its_length_and_catches_with_the_nearer_end() {
        let near = [1000, 4000];
        assert_eq!(drag(Grip::Whole, (1040, 3990), &near, 50, ROOM), ((1050, 4000), Caught { at: 4000, caught: true }));
        assert_eq!(drag(Grip::Whole, (1010, 3960), &near, 50, ROOM), ((1000, 3950), Caught { at: 1000, caught: true }));
        assert_eq!(drag(Grip::Whole, (9000, 11_000), &[], 50, ROOM).0, (8000, 10_000));
    }

    #[test]
    fn a_step_there_and_back_ends_where_it_began() {
        for fps in [24, 25, 30, 60] {
            let mut at = 0;
            for _ in 0..100 {
                at = step(at, 1, fps, 100_000);
            }
            assert_eq!(at, (100 * 1000 + u64::from(fps) / 2) / u64::from(fps), "{fps}");
            assert_eq!(step(at, -100, fps, 100_000), 0);
        }
        assert_eq!(step(990, 10, 30, 1000), 1000);
        assert_eq!(step(20, -10, 30, 1000), 0);
    }

    #[test]
    fn a_closer_look_keeps_its_place_and_stays_inside() {
        let whole = Sight::whole(100_000);
        let near = whole.closer(4.0, 50_000, 100_000);
        assert_eq!(near, Sight { from: 37_500, span: 25_000, lead: 0 });
        assert!((near.place(50_000) - whole.place(50_000)).abs() < 1e-3);
        assert_eq!(near.closer(1.0, 50_000, 100_000), whole);
        assert_eq!(whole.closer(1000.0, 100_000, 100_000).span, 2500, "no nearer than the closest");
        assert_eq!(near.moved(1_000_000, 100_000).from, 75_000);
        assert_eq!(near.moved(-1_000_000, 100_000).from, 0);
        assert_eq!(near.follow(90_000, 100_000).from, 75_000);
        assert_eq!(near.follow(40_000, 100_000), near);
        assert_eq!(near.inside(10_000), Sight { from: 0, span: 10_000, lead: 0 });
        // two seconds are cut off at the start: what is left stands where it stood, and closes up afterwards
        let cut = Sight { lead: 2000, ..Sight::whole(10_000) };
        assert_eq!((cut.place(0), cut.place(8000), cut.moment(0.5)), (0.2, 1.0, 3000));
        assert_eq!((cut.stretch(), cut.inside(8000)), ((0, 8000), Sight::whole(8000)));
        assert_eq!(near.moment(near.place(41_234)), 41_234);
    }

    #[test]
    fn only_the_seen_part_of_a_block_is_shown() {
        let sight = Sight { from: 1000, span: 1000, lead: 0 };
        assert_eq!(sight.seen((1250, 1500)), Some((0.25, 0.5)));
        assert_eq!(sight.seen((0, 5000)), Some((-1.0, 4.0)), "it goes on beyond both ends");
        assert_eq!(sight.seen((0, 1000)), None);
        assert_eq!(sight.seen((2000, 3000)), None);
    }

    #[test]
    fn marks_close_together_are_one_and_part_when_seen_nearer() {
        let marks = [1000, 1010, 1020, 5000];
        assert_eq!(stacks(&marks, 100), [0..3, 3..4]);
        assert_eq!(stacks(&marks, 5), [0..1, 1..2, 2..3, 3..4]);
        assert_eq!(stacks(&[], 5), []);
        assert_eq!(parting(&marks[..3], 0.01, 10_000), Some(10.0));
        assert_eq!(parting(&[7, 7], 0.01, 10_000), None);
    }
}
