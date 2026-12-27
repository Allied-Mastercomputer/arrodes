//! Turns pixels of the desktop into places on the screen and back. These come from the mouse and the monitors; sizes of the
//! interface come from the design tokens and never pass through here.

use arrodes_core::area::Area;
use arrodes_core::port::Monitor;
use gpui_kit::{point, px, size, Bounds, Pixels, Point, Size};

/// A place in a picture, in its pixels.
pub type Place = (f32, f32);

/// How a picture lies in a window: the pixel in the upper left corner, and how large a pixel is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub origin: Place,
    pub zoom: f32,
}

#[allow(clippy::cast_precision_loss, reason = "a desktop is far smaller than what f32 holds exactly")]
fn float(number: i32) -> f32 {
    number as f32
}

impl View {
    /// A window that covers `monitor`, over a picture whose first pixel is at `start` on the desktop.
    pub fn of_monitor(monitor: &Monitor, start: (i32, i32)) -> Self {
        let origin = (float(monitor.area.left - start.0), float(monitor.area.top - start.1));
        Self { origin, zoom: 1.0 / monitor.scale }
    }

    /// A picture in the middle of a window, as large as fits and never larger than it is.
    pub fn centered(picture: Area, window: Bounds<Pixels>, scale: f32) -> Self {
        let (width, height) = (float(picture.width.cast_signed()), float(picture.height.cast_signed()));
        let (across, down) = (f32::from(window.size.width), f32::from(window.size.height));
        // three quarters leave room for the tools
        let zoom = (across * 0.75 / width).min(down * 0.75 / height).min(1.0 / scale);
        let origin = ((width - across / zoom) / 2.0, (height - down / zoom) / 2.0);
        Self { origin, zoom }
    }

    /// A part of a picture in the middle of a room, as large as fits and never larger than it is.
    pub fn fitted(part: kurbo::Rect, room: Size<Pixels>, scale: f32) -> Self {
        #[allow(clippy::cast_possible_truncation, reason = "the size of a picture")]
        let (width, height) = (part.width().max(1.0) as f32, part.height().max(1.0) as f32);
        let zoom = (f32::from(room.width) / width).min(f32::from(room.height) / height).min(1.0 / scale).max(0.01);
        Self { origin: Self::middle(part, room, zoom), zoom }
    }

    /// The pixel in the upper left corner when the part stands in the middle of the room.
    pub fn middle(part: kurbo::Rect, room: Size<Pixels>, zoom: f32) -> Place {
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
        let (x, y) = (part.center().x as f32, part.center().y as f32);
        (x - f32::from(room.width) / zoom / 2.0, y - f32::from(room.height) / zoom / 2.0)
    }

    /// The same picture, further down in the window.
    pub fn lowered(self, by: Pixels) -> Self {
        Self { origin: (self.origin.0, self.origin.1 - f32::from(by) / self.zoom), ..self }
    }

    pub fn to_picture(self, place: Point<Pixels>) -> Place {
        (f32::from(place.x) / self.zoom + self.origin.0, f32::from(place.y) / self.zoom + self.origin.1)
    }

    pub fn to_window(self, place: Place) -> Point<Pixels> {
        point(px((place.0 - self.origin.0) * self.zoom), px((place.1 - self.origin.1) * self.zoom))
    }

    pub fn length(self, pixels: f32) -> Pixels {
        px(pixels * self.zoom)
    }

    /// A length in the window as whole pixels of the picture.
    pub fn reach(self, length: Pixels) -> i32 {
        whole(f32::from(length) / self.zoom)
    }

    pub fn bounds(self, area: Area) -> Bounds<Pixels> {
        let origin = self.to_window((float(area.left), float(area.top)));
        let (width, height) = (float(area.width.cast_signed()), float(area.height.cast_signed()));
        Bounds { origin, size: size(self.length(width), self.length(height)) }
    }
}

fn whole(number: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation, reason = "a place on a desktop is far inside the range of i32")]
    let whole = number.round() as i32;
    whole
}

pub fn round(place: Place) -> (i32, i32) {
    (whole(place.0), whole(place.1))
}

/// A part of a window that shows `monitor`, in pixels of the desktop.
pub fn on_desktop(monitor: &Monitor, bounds: Bounds<Pixels>) -> Area {
    let pixels = |length: Pixels| whole(f32::from(length) * monitor.scale);
    // a size is never made smaller, else the last line of pixels is cut off; a hair above a whole number is only a rounding
    let room = |length: Pixels| whole((f32::from(length) * monitor.scale - 0.01).ceil());
    let (left, top) = (monitor.area.left + pixels(bounds.origin.x), monitor.area.top + pixels(bounds.origin.y));
    Area::between((left, top), (left + room(bounds.size.width), top + room(bounds.size.height)))
}

/// A size of the interface in pixels of `monitor`.
pub fn physical(monitor: &Monitor, length: Pixels) -> i32 {
    whole(f32::from(length) * monitor.scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Monitor =
        Monitor { id: 1, area: Area { left: -2880, top: 100, width: 2880, height: 1620 }, scale: 1.5, primary: false };

    #[test]
    fn a_place_goes_to_the_picture_and_back_on_a_scaled_monitor() {
        let view = View::of_monitor(&LAPTOP, (-2880, 0));
        let place = point(px(100.0), px(40.0));
        assert_eq!(view.to_picture(place), (150.0, 160.0));
        assert_eq!(view.to_window((150.0, 160.0)), place);
    }

    #[test]
    fn a_part_of_the_window_is_found_on_the_desktop() {
        let bounds = Bounds { origin: point(px(10.0), px(20.0)), size: size(px(100.0), px(50.0)) };
        assert_eq!(on_desktop(&LAPTOP, bounds), Area { left: -2865, top: 130, width: 150, height: 75 });
        let odd = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(100.2), px(55.4)) };
        assert_eq!((on_desktop(&LAPTOP, odd).width, on_desktop(&LAPTOP, odd).height), (151, 84), "nothing is cut off");
    }

    #[test]
    fn a_large_picture_is_made_smaller_and_centered() {
        let window = Bounds { origin: Point::default(), size: size(px(1000.0), px(800.0)) };
        let picture = Area { left: 0, top: 0, width: 3000, height: 1000 };
        let bounds = View::centered(picture, window, 1.0).bounds(picture);
        assert_eq!((bounds.origin.x, bounds.size.width), (px(125.0), px(750.0)));
    }
}
