//! The streams of a screen cast: the newest picture of each, and the pointer that comes along with it.
//!
//! Where the desktop sends the pointer apart, it is not in the picture: its place and its look are read from what every
//! buffer carries. When only the pointer has moved, a buffer comes without a picture. Its memory still holds an older one,
//! so it is marked as corrupted or as empty.
//!
//! The order of the calls follows the example `streams` of the `pipewire` crate (MIT).

use std::io::Cursor;
use std::mem::size_of;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use pipewire as pw;
use pw::buffer::Buffer;
use pw::properties::properties;
use pw::spa;
use pw::stream::{StreamFlags, StreamState};
use spa::buffer::meta::{MetaBitmap, MetaCursor, MetaHeader, MetaHeaderFlags, MetaVideoCrop};
use spa::buffer::{ChunkFlags, Data, DataType};
use spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use spa::param::video::{VideoFormat, VideoInfoRaw};
use spa::param::ParamType;
use spa::pod::serialize::PodSerializer;
use spa::pod::{object, property, ChoiceValue, Object, Pod, Property, Value};
use spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Direction, Fraction, Id, Rectangle, SpaTypes};

use crate::media::Fault;

/// The largest pointer that is taken, in pixels a side. Desktops offer up to 384.
const LARGEST: usize = 1024;

/// How the pointer looks.
#[derive(Clone, PartialEq, Eq)]
pub struct Arrow {
    pub picture: Arc<Bitmap>,
    /// The point of the picture that points.
    pub tip: (i32, i32),
}

/// What a stream shows now.
#[derive(Default)]
pub struct Shown {
    pub picture: Option<Bitmap>,
    /// Where the pointer is in the picture; `None` when it is elsewhere, or is part of the picture.
    pub place: Option<(i32, i32)>,
    /// `None` while an app hides the pointer.
    pub arrow: Option<Arrow>,
}

/// One stream, as the thread that reads it and the one that draws share it.
#[derive(Default)]
pub struct Seen {
    shown: Mutex<Shown>,
    changes: AtomicU64,
    over: AtomicBool,
    fault: Mutex<Option<String>>,
}

impl Seen {
    pub fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Grows with every new picture and every move of the pointer: a still screen sends none.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    /// Whether the desktop has ended the stream, as when the person stops sharing.
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    pub fn fault(&self) -> Option<Fault> {
        self.fault.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(Fault::of)
    }

    fn end(&self, why: Option<String>) {
        if why.is_some() {
            *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = why;
        }
        self.over.store(true, Ordering::Relaxed);
    }
}

/// The streams of one cast. They are read until this is dropped.
pub struct Streams {
    pub all: Vec<Arc<Seen>>,
    quit: pw::channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Streams {
    /// Reads the streams with the numbers `nodes` over the connection of the portal.
    pub fn open(remote: OwnedFd, nodes: Vec<u32>) -> Self {
        let all: Vec<Arc<Seen>> = nodes.iter().map(|_| Arc::default()).collect();
        let (quit, asked) = pw::channel::channel();
        let read = all.clone();
        let thread = std::thread::spawn(move || {
            let streams: Vec<_> = nodes.into_iter().zip(read.iter().cloned()).collect();
            if let Err(error) = run(remote, streams, asked) {
                for seen in &read {
                    seen.end(Some(error.to_string()));
                }
            }
        });
        Self { all, quit, thread: Some(thread) }
    }
}

impl Drop for Streams {
    fn drop(&mut self) {
        // a thread that has ended by itself hears nothing any more
        let _ = self.quit.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(remote: OwnedFd, streams: Vec<(u32, Arc<Seen>)>, asked: pw::channel::Receiver<()>) -> Result<(), pw::Error> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    let mut open = Vec::new();
    for (node, seen) in streams {
        let stream = pw::stream::StreamRc::new(
            core.clone(),
            "arrodes",
            properties! {
                *pw::keys::MEDIA_TYPE => "Video",
                *pw::keys::MEDIA_CATEGORY => "Capture",
                *pw::keys::MEDIA_ROLE => "Screen",
            },
        )?;
        let listener = stream
            .add_local_listener_with_user_data(Reader { seen, format: VideoInfoRaw::new() })
            .state_changed(|_, reader, _, now| match now {
                StreamState::Error(why) => reader.seen.end(Some(why)),
                StreamState::Unconnected => reader.seen.end(None),
                _ => {}
            })
            .param_changed(|stream, reader, id, param| {
                let Some(param) = param.filter(|_| id == ParamType::Format.as_raw()) else { return };
                if reader.format.parse(param).is_err() {
                    return reader.seen.end(Some("the desktop sends pictures of an unknown form".to_owned()));
                }
                let wanted = wanted_buffers();
                let mut wanted: Vec<&Pod> = wanted.iter().filter_map(|bytes| Pod::from_bytes(bytes)).collect();
                if let Err(error) = stream.update_params(&mut wanted) {
                    reader.seen.end(Some(error.to_string()));
                }
            })
            .process(|stream, reader| {
                while let Some(mut buffer) = stream.dequeue_buffer() {
                    reader.take(&mut buffer);
                }
            })
            .register()?;
        let formats = written(formats());
        let mut formats: Vec<&Pod> = formats.iter().filter_map(|bytes| Pod::from_bytes(bytes)).collect();
        // a stream that ends must not be joined to another one
        let flags = StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::DONT_RECONNECT;
        stream.connect(Direction::Input, Some(node), flags, &mut formats)?;
        open.push((listener, stream));
    }
    let ends = main.clone();
    let _asked = asked.attach(main.loop_(), move |()| ends.quit());
    main.run();
    Ok(())
}

/// Writes a parameter as `PipeWire` reads it.
fn written(object: Object) -> Option<Vec<u8>> {
    let written = PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object));
    written.ok().map(|(bytes, _)| bytes.into_inner())
}

/// The forms of a picture that can be read, all with four bytes a pixel, in any size and at any rate.
fn formats() -> Object {
    let size = |width, height| Rectangle { width, height };
    let rate = |num| Fraction { num, denom: 1 };
    object! {
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA
        ),
        property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            size(1920, 1080),
            size(1, 1),
            size(16384, 16384)
        ),
        property!(FormatProperties::VideoFramerate, Choice, Range, Fraction, rate(60), rate(0), rate(1000)),
    }
}

/// How the buffers should be: in memory that can be read, with the visible part, the pointer and whether they are whole.
fn wanted_buffers() -> Vec<Vec<u8>> {
    let memory = [DataType::MemPtr, DataType::MemFd].iter().fold(0, |all, kind| all | (1 << kind.as_raw()));
    let kinds = ChoiceEnum::Flags { default: memory, flags: vec![memory] };
    let buffers = object! {
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        Property::new(spa::sys::SPA_PARAM_BUFFERS_dataType, choice(kinds)),
    };
    let fixed = |kind, size: usize| meta(kind, Value::Int(bytes(size)));
    // a range, because desktops keep room for pointers of different sizes and leave the pointer out when it does not fit
    let pointer = ChoiceEnum::Range { default: pointer_bytes(256), min: pointer_bytes(1), max: pointer_bytes(LARGEST) };
    let all = [
        buffers,
        fixed(spa::sys::SPA_META_Header, size_of::<spa::sys::spa_meta_header>()),
        fixed(spa::sys::SPA_META_VideoCrop, size_of::<spa::sys::spa_meta_region>()),
        meta(spa::sys::SPA_META_Cursor, choice(pointer)),
    ];
    all.into_iter().filter_map(written).collect()
}

fn choice(kinds: ChoiceEnum<i32>) -> Value {
    Value::Choice(ChoiceValue::Int(Choice(ChoiceFlags::empty(), kinds)))
}

fn meta(kind: u32, size: Value) -> Object {
    object! {
        SpaTypes::ObjectParamMeta,
        ParamType::Meta,
        Property::new(spa::sys::SPA_PARAM_META_type, Value::Id(Id(kind))),
        Property::new(spa::sys::SPA_PARAM_META_size, size),
    }
}

fn bytes(size: usize) -> i32 {
    i32::try_from(size).unwrap_or(i32::MAX)
}

/// The room a pointer of so many pixels a side takes.
fn pointer_bytes(side: usize) -> i32 {
    bytes(size_of::<spa::sys::spa_meta_cursor>() + size_of::<spa::sys::spa_meta_bitmap>() + side * side * 4)
}

/// Reads the buffers of one stream.
struct Reader {
    seen: Arc<Seen>,
    format: VideoInfoRaw,
}

impl Reader {
    fn take(&mut self, buffer: &mut Buffer<'_>) {
        let whole = !buffer.find_meta::<MetaHeader>().is_some_and(|h| h.flags().contains(MetaHeaderFlags::CORRUPTED));
        let size = self.format.size();
        let all = Area { left: 0, top: 0, width: size.width, height: size.height };
        // the stream of a window can be larger than the window
        let part = buffer
            .find_meta::<MetaVideoCrop>()
            .map(MetaVideoCrop::meta_region)
            .filter(|region| region.is_valid())
            .and_then(|region| {
                let (corner, size) = (region.position(), region.size());
                Area { left: corner.x, top: corner.y, width: size.width, height: size.height }.within(all)
            })
            .unwrap_or(all);
        let mut shown = self.seen.shown();
        let mut changed = false;
        if let Some(pointer) = buffer.find_meta::<MetaCursor>() {
            let at = pointer.position();
            let place = pointer.is_valid().then_some((at.x - part.left, at.y - part.top));
            // a look comes only when it is a new one
            let arrow = pointer.bitmap().filter(|look| look.is_valid());
            let arrow = arrow.map(|look| arrow_of(look, (pointer.hotspot().x, pointer.hotspot().y)));
            changed = shown.place != place || arrow.as_ref().is_some_and(|arrow| *arrow != shown.arrow);
            shown.place = place;
            if let Some(arrow) = arrow {
                shown.arrow = arrow;
            }
        }
        let data = buffer.datas_mut().first_mut().filter(|_| whole);
        if let Some(picture) = data.and_then(|data| picture_of(data, self.format.format(), size.width, part)) {
            shown.picture = Some(picture);
            changed = true;
        }
        drop(shown);
        if changed {
            self.seen.changes.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The picture of a buffer; `None` when it has no new one.
fn picture_of(data: &mut Data, format: VideoFormat, width: u32, part: Area) -> Option<Bitmap> {
    let chunk = data.chunk();
    if chunk.size() == 0 || chunk.flags().contains(ChunkFlags::CORRUPTED) {
        return None;
    }
    let (offset, stride) = (chunk.offset() as usize, usize::try_from(chunk.stride()).ok()?);
    let stride = if stride == 0 { width as usize * 4 } else { stride };
    pixels(data.data()?.get(offset..)?, stride, part, format)
}

/// The look of the pointer; `None` when it is hidden. Its colours are already weakened by how much they cover, as they
/// are where one picture is laid over another.
fn arrow_of(look: &MetaBitmap, tip: (i32, i32)) -> Option<Arrow> {
    let size = look.size();
    let sides = 1..=LARGEST;
    if !sides.contains(&(size.width as usize)) || !sides.contains(&(size.height as usize)) {
        return None;
    }
    let stride = usize::try_from(look.stride()).ok()?;
    let all = Area { left: 0, top: 0, width: size.width, height: size.height };
    let picture = pixels(look.bitmap_data()?, stride, all, look.format())?;
    Some(Arrow { picture: Arc::new(picture), tip })
}

/// Reads `part` out of rows that are `stride` bytes apart.
fn pixels(bytes: &[u8], stride: usize, part: Area, format: VideoFormat) -> Option<Bitmap> {
    let red_first = [VideoFormat::RGBx, VideoFormat::RGBA].contains(&format);
    let covers = [VideoFormat::BGRx, VideoFormat::RGBx].contains(&format);
    if !red_first && ![VideoFormat::BGRx, VideoFormat::BGRA].contains(&format) {
        return None;
    }
    let (left, top) = (usize::try_from(part.left).ok()?, usize::try_from(part.top).ok()?);
    let row = part.width as usize * 4;
    let mut all = Vec::with_capacity(row * part.height as usize);
    for y in top..top + part.height as usize {
        let from = y * stride + left * 4;
        all.extend_from_slice(bytes.get(from..from + row)?);
    }
    if covers {
        // the fourth byte says nothing
        all.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    }
    if red_first {
        all.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    }
    Bitmap::new(part.width, part.height, all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: Area = Area { left: 1, top: 1, width: 1, height: 2 };

    /// Two pixels a row and four bytes that belong to none.
    fn rows() -> Vec<u8> {
        (0..3).flat_map(|y| [y, y, y, y, y * 10, y * 10 + 1, y * 10 + 2, y * 10 + 3, 99, 99, 99, 99]).collect()
    }

    #[test]
    fn a_part_is_read_out_of_longer_rows() {
        let read = pixels(&rows(), 12, PART, VideoFormat::BGRA).unwrap();
        assert_eq!(read.bgra(), [10, 11, 12, 13, 20, 21, 22, 23]);
    }

    #[test]
    fn the_colours_get_into_their_order() {
        let read = pixels(&rows(), 12, PART, VideoFormat::RGBx).unwrap();
        assert_eq!(read.bgra(), [12, 11, 10, 255, 22, 21, 20, 255]);
    }

    #[test]
    fn a_buffer_that_is_too_short_has_no_picture() {
        assert!(pixels(&rows()[..20], 12, PART, VideoFormat::BGRx).is_none());
        assert!(pixels(&rows(), 12, PART, VideoFormat::NV12).is_none());
    }

    #[test]
    fn the_parameters_can_be_written() {
        assert!(written(formats()).is_some_and(|bytes| Pod::from_bytes(&bytes).is_some()));
        assert_eq!(wanted_buffers().len(), 4);
    }
}
