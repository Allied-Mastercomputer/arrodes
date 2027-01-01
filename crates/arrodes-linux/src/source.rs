//! What a recording shows: the streams of the screen cast, cut to the region and put together to one picture with the
//! pointer in it.

use std::os::fd::AsFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arrodes_common::mixer::lay;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Monitor, RecordPlan};

use crate::media::Fault;
use crate::portal::Cast;
use crate::stream::{Arrow, Seen, Shown, Streams};

/// How long the first picture may take once the person has chosen.
const FIRST: Duration = Duration::from_secs(5);
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// Where a stream is seen in the video.
struct View {
    seen: Arc<Seen>,
    /// The wanted part of its pictures.
    from: Area,
    /// Where that part stands in the video.
    to: Area,
}

/// The pictures of a recording.
pub struct Source {
    /// The size of the video.
    pub size: (u32, u32),
    views: Vec<View>,
    /// Held, not read: the views share what these read. They end before the cast does.
    _streams: Streams,
    _cast: Cast,
}

impl Source {
    /// Waits for the first picture of each stream. What is not as the plan wants it is told to `problem`.
    pub fn open(cast: Cast, plan: &RecordPlan, problem: impl Fn(&str)) -> Result<Self, Fault> {
        let remote = cast.remote.as_fd().try_clone_to_owned().map_err(Fault::of)?;
        let streams = Streams::open(remote, cast.shared.iter().map(|shared| shared.node).collect());
        let begun = Instant::now();
        let mut frames = Vec::new();
        for seen in &streams.all {
            frames.push(first(seen, begun));
        }
        let monitors: Vec<Option<Monitor>> =
            cast.shared.iter().map(|shared| shared.position.and_then(crate::screen::monitor_at)).collect();
        let (size, views) = if is_wide(plan) {
            let mut views = Vec::new();
            for ((seen, frame), monitor) in streams.all.iter().zip(frames).zip(monitors) {
                let Some(monitor) = monitor else { continue };
                if let Some((from, to)) = share_of(plan.area, monitor.area, frame?) {
                    views.push(View { seen: seen.clone(), from, to });
                }
            }
            if views.is_empty() {
                return Err(Fault::of("none of the chosen screens shows a part of the region"));
            }
            let size = plan.area.even();
            let covered: u64 = views.iter().map(|view| points(view.to)).sum();
            if covered < points(plan.area) {
                problem("not every screen of the region was chosen: what is missing is black in the video");
            }
            ((size.width, size.height), views)
        } else {
            let (Some(seen), Some(frame)) = (streams.all.first(), frames.into_iter().next()) else {
                return Err(Fault::of("the desktop shares nothing"));
            };
            let other = monitors.first().copied().flatten().is_some_and(|monitor| monitor.id != plan.monitor.id);
            if other && plan.area != plan.monitor.area {
                problem("another screen was chosen than the one of the region");
            }
            let from = part_of(plan, frame?).ok_or_else(|| Fault::of("the region is empty"))?;
            let to = Area { left: 0, top: 0, ..from };
            ((from.width, from.height), vec![View { seen: seen.clone(), from, to }])
        };
        Ok(Self { size, views, _streams: streams, _cast: cast })
    }

    /// Grows with every new picture and every move of the pointer.
    pub fn changes(&self) -> u64 {
        self.views.iter().map(|view| view.seen.changes()).sum()
    }

    /// Whether the desktop has ended the cast, as when the person stops sharing.
    pub fn is_over(&self) -> bool {
        self.views.iter().any(|view| view.seen.is_over())
    }

    /// The newest picture in the size of the video, and where the pointer is in it. What no stream shows is black.
    pub fn picture(&self, shows_arrow: bool) -> Option<(Bitmap, Option<(i32, i32)>)> {
        let mut whole = None;
        let mut pointer = None;
        for view in &self.views {
            let shown = view.seen.shown();
            let Some(frame) = &shown.picture else { continue };
            let Some((part, at)) = put(frame, view, self.size, &mut whole) else { continue };
            pointer = pointer.or_else(|| point(&shown, part, at));
        }
        let mut whole = whole?;
        // the pointer is laid over all of them: near an edge it reaches from one screen into the next
        let place = pointer.map(|(place, arrow)| {
            if let Some(arrow) = arrow.filter(|_| shows_arrow) {
                lay(&mut whole, &arrow.picture, place.0 - arrow.tip.0, place.1 - arrow.tip.1);
            }
            place
        });
        let inside = |&(x, y): &(i32, i32)| {
            let (x, y) = (u32::try_from(x), u32::try_from(y));
            x.is_ok_and(|x| x < self.size.0) && y.is_ok_and(|y| y < self.size.1)
        };
        Some((whole, place.filter(inside)))
    }
}

/// Waits for the first picture of a stream and tells its size.
fn first(seen: &Seen, begun: Instant) -> Result<(u32, u32), Fault> {
    while begun.elapsed() < FIRST {
        if let Some(frame) = &seen.shown().picture {
            return Ok((frame.width(), frame.height()));
        }
        if let Some(fault) = seen.fault() {
            return Err(fault);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(Fault::of("the desktop sent no picture"))
}

/// Puts the wanted part of a picture into the video. Returns the part that was there and the place it got.
fn put(frame: &Bitmap, view: &View, size: (u32, u32), whole: &mut Option<Bitmap>) -> Option<(Area, Area)> {
    let part = view.from.within(frame.bounds())?;
    // most often the picture is the video
    if whole.is_none() && part == frame.bounds() && (part.width, part.height) == size {
        *whole = Some(frame.clone());
        return Some((part, view.to));
    }
    let cut = frame.crop(part)?;
    let cut = if (part.width, part.height) == (view.to.width, view.to.height) {
        cut
    } else if part == view.from {
        // a screen with another scale than the largest one
        cut.stretched(view.to.width, view.to.height)
    } else {
        // a window that has changed its size is drawn as large as it fits, in the middle
        cut.fitted(view.to.width, view.to.height)
    };
    let middle = |all: u32, one: u32| (all.saturating_sub(one) / 2).cast_signed();
    let at = Area {
        left: view.to.left + middle(view.to.width, cut.width()),
        top: view.to.top + middle(view.to.height, cut.height()),
        width: cut.width(),
        height: cut.height(),
    };
    whole.get_or_insert_with(|| Bitmap::filled(size.0, size.1, BLACK)).put(&cut, at.left, at.top);
    Some((part, at))
}

/// Where the pointer is in the video, and how it looks there, once `part` of the picture stands at `at`.
fn point(shown: &Shown, part: Area, at: Area) -> Option<((i32, i32), Option<Arrow>)> {
    let (x, y) = shown.place?;
    let along = |length: i32| scaled(length.into(), at.width, part.width);
    let down = |length: i32| scaled(length.into(), at.height, part.height);
    let place = (at.left + along(x - part.left)?, at.top + down(y - part.top)?);
    let arrow = shown.arrow.as_ref().map(|arrow| {
        if (at.width, at.height) == (part.width, part.height) {
            return arrow.clone();
        }
        let side = |long: u32, to: u32, of: u32| {
            u32::try_from(u64::from(long) * u64::from(to) / u64::from(of.max(1))).unwrap_or(long).max(1)
        };
        let (width, height) = (arrow.picture.width(), arrow.picture.height());
        let picture = arrow.picture.stretched(side(width, at.width, part.width), side(height, at.height, part.height));
        let tip = (along(arrow.tip.0).unwrap_or_default(), down(arrow.tip.1).unwrap_or_default());
        Arrow { picture: Arc::new(picture), tip }
    });
    Some((place, arrow))
}

fn scaled(length: i64, to: u32, of: u32) -> Option<i32> {
    i32::try_from(length * i64::from(to) / i64::from(of.max(1))).ok()
}

fn points(area: Area) -> u64 {
    u64::from(area.width) * u64::from(area.height)
}

/// Whether the region reaches beyond its monitor, so that several have to be put together.
pub fn is_wide(plan: &RecordPlan) -> bool {
    plan.app.is_none() && plan.area.within(plan.monitor.area) != Some(plan.area)
}

/// The place in a frame of a monitor that shows `area`, which is given in desktop pixels.
fn in_frame(area: Area, monitor: Area, frame: (u32, u32)) -> Option<Area> {
    let whole = Area { left: 0, top: 0, width: frame.0, height: frame.1 };
    let across = |at: i64| scaled(at, frame.0, monitor.width);
    let down = |at: i64| scaled(at, frame.1, monitor.height);
    Area {
        left: across(i64::from(area.left) - i64::from(monitor.left))?,
        top: down(i64::from(area.top) - i64::from(monitor.top))?,
        width: u32::try_from(across(area.width.into())?).ok()?,
        height: u32::try_from(down(area.height.into())?).ok()?,
    }
    .within(whole)
    .filter(|part| part.width > 0 && part.height > 0)
}

/// Which part of a frame is the video, when it is of one monitor or window.
fn part_of(plan: &RecordPlan, frame: (u32, u32)) -> Option<Area> {
    let part = if plan.area == plan.monitor.area || plan.app.is_some() {
        Some(Area { left: 0, top: 0, width: frame.0, height: frame.1 })
    } else {
        in_frame(plan.area, plan.monitor.area, frame)
    };
    part.map(Area::even).filter(|part| part.width > 0 && part.height > 0)
}

/// What a monitor shows of a region over several of them: the part of its frame, and the place of it in the video.
fn share_of(region: Area, monitor: Area, frame: (u32, u32)) -> Option<(Area, Area)> {
    let part = region.within(monitor)?;
    let to = Area { left: part.left - region.left, top: part.top - region.top, ..part };
    Some((in_frame(part, monitor, frame)?, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Area = Area { left: 0, top: 0, width: 40, height: 20 };
    const RIGHT: Area = Area { left: 40, top: 0, width: 40, height: 20 };
    const REGION: Area = Area { left: 30, top: 5, width: 20, height: 10 };

    fn view(from: Area, to: Area) -> View {
        View { seen: Arc::default(), from, to }
    }

    #[test]
    fn a_region_over_two_monitors_takes_a_part_of_each() {
        let corner = |left, top| Area { left, top, width: 10, height: 10 };
        assert_eq!(share_of(REGION, LEFT, (40, 20)), Some((corner(30, 5), corner(0, 0))));
        assert_eq!(share_of(REGION, RIGHT, (40, 20)), Some((corner(0, 5), corner(10, 0))));
        assert_eq!(share_of(LEFT, RIGHT, (40, 20)), None);
    }

    #[test]
    fn a_monitor_with_fewer_pixels_is_cut_in_its_own() {
        let (from, to) = share_of(REGION, RIGHT, (20, 10)).unwrap();
        assert_eq!(from, Area { left: 0, top: 2, width: 5, height: 5 });
        assert_eq!((to.width, to.height), (10, 10));
    }

    #[test]
    fn the_parts_stand_beside_each_other() {
        let (red, blue) = (Bitmap::filled(40, 20, [0, 0, 255, 255]), Bitmap::filled(40, 20, [255, 0, 0, 255]));
        let mut whole = None;
        for (frame, monitor) in [(&red, LEFT), (&blue, RIGHT)] {
            let (from, to) = share_of(REGION, monitor, (40, 20)).unwrap();
            put(frame, &view(from, to), (20, 10), &mut whole);
        }
        let whole = whole.unwrap();
        assert_eq!(whole.bgra()[9 * 4..11 * 4], [0, 0, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn the_pointer_goes_along_with_its_part() {
        let shown = Shown { place: Some((12, 7)), ..Shown::default() };
        let (part, at) =
            (Area { left: 10, top: 5, width: 10, height: 10 }, Area { left: 0, top: 0, width: 20, height: 20 });
        assert!(point(&shown, part, at).is_some_and(|(place, arrow)| place == (4, 4) && arrow.is_none()));
        assert!(point(&Shown::default(), part, at).is_none());
    }

    #[test]
    fn a_window_that_got_smaller_stands_in_the_middle() {
        let whole = Area { left: 0, top: 0, width: 40, height: 20 };
        let small = Bitmap::filled(20, 10, [9, 9, 9, 255]);
        let mut video = None;
        let (_, at) = put(&small, &view(whole, whole), (40, 20), &mut video).unwrap();
        assert_eq!(at, Area { left: 10, top: 5, width: 20, height: 10 });
    }
}
