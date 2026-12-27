//! The cameras of the machine over `Video4Linux`, and their pictures through `GStreamer`.
//!
//! Listing the cameras and their modes is ported from the crate `cap-camera` of Cap (MIT, see THIRD-PARTY-NOTICES.md).
//! The settings are the controls of `Video4Linux`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{
    nearest, Camera, CameraInfo, CameraMode, CameraState, Cameras, Control, ControlRange, Flicker,
};
use arrodes_core::port::{PortError, PortResult};
use gstreamer as gst;
use gstreamer_app as gst_app;
use v4l::capability::Flags as CapabilityFlags;
use v4l::control::{Control as Written, Flags as ControlFlags, Value};
use v4l::frameinterval::FrameIntervalEnum;
use v4l::framesize::FrameSizeEnum;
use v4l::video::Capture;
use v4l::{Device, FourCC};

use crate::media::{picture, Fault, Line};

/// What `GStreamer` can read, the best first: compressed pictures reach larger sizes on a USB bus.
const FOURCCS: [[u8; 4]; 4] = [*b"MJPG", *b"NV12", *b"YUYV", *b"UYVY"];
/// The sizes and rates offered by a camera that takes any within a range.
const STEPWISE_SIZES: [(u32, u32); 5] = [(1920, 1080), (1280, 720), (960, 540), (640, 480), (640, 360)];
const STEPWISE_RATES: [u32; 4] = [60, 30, 24, 15];
/// How long until a camera that is gone or taken is looked for again.
const AGAIN: Duration = Duration::from_secs(1);

/// The numbers of the controls here and below are those of `videodev2.h`.
const AUTO_WHITE_BALANCE: u32 = 0x0098_090c;
const POWER_LINE: u32 = 0x0098_0918;
const AUTO_HUE: u32 = 0x0098_0919;
const AUTO_EXPOSURE: u32 = 0x009a_0901;
const AUTO_FOCUS: u32 = 0x009a_090c;
/// The choices of the automatic exposure.
const EXPOSURE_BY_HAND: i64 = 1;
const EXPOSURE_BY_CAMERA: i64 = 3;

/// Each setting with its control and the control that lets the camera set it by itself.
const CONTROLS: [(Control, u32, Option<u32>); 10] = [
    (Control::Brightness, 0x0098_0900, None),
    (Control::Contrast, 0x0098_0901, None),
    (Control::Saturation, 0x0098_0902, None),
    (Control::Hue, 0x0098_0903, Some(AUTO_HUE)),
    (Control::Sharpness, 0x0098_091b, None),
    (Control::Backlight, 0x0098_091c, None),
    (Control::WhiteBalance, 0x0098_091a, Some(AUTO_WHITE_BALANCE)),
    (Control::Exposure, 0x009a_0902, Some(AUTO_EXPOSURE)),
    (Control::Focus, 0x009a_090a, Some(AUTO_FOCUS)),
    (Control::Zoom, 0x009a_090d, None),
];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The device files of the cameras, each with the name that stays when it is plugged in again.
fn devices() -> Vec<(String, PathBuf, String)> {
    let number = |path: &Path| path.file_name()?.to_str()?.strip_prefix("video")?.parse::<u32>().ok();
    let mut paths: Vec<PathBuf> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| number(path).is_some())
        .collect();
    paths.sort_by_key(|path| number(path));
    let lasting: Vec<(PathBuf, String)> = std::fs::read_dir("/dev/v4l/by-id")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.path().canonicalize().ok()?, entry.file_name().into_string().ok()?)))
        .collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let about = Device::with_path(&path).ok()?.query_caps().ok()?;
            let delivers = about.capabilities.contains(CapabilityFlags::VIDEO_CAPTURE | CapabilityFlags::STREAMING);
            let id = lasting.iter().find(|(at, _)| *at == path).map(|(_, id)| id.clone());
            let id = id.unwrap_or_else(|| path.display().to_string());
            let name = if about.card.is_empty() { id.clone() } else { about.card };
            delivers.then_some((id, path, name))
        })
        .collect()
}

fn sizes(device: &Device, fourcc: FourCC) -> Vec<(u32, u32)> {
    device
        .enum_framesizes(fourcc)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|size| match size.size {
            FrameSizeEnum::Discrete(size) => vec![(size.width, size.height)],
            FrameSizeEnum::Stepwise(range) => {
                let inside = |value: u32, min: u32, max: u32, step: u32| {
                    value >= min && value <= max && (step == 0 || (value - min).is_multiple_of(step))
                };
                let mut sizes: Vec<_> = STEPWISE_SIZES
                    .into_iter()
                    .filter(|(width, height)| {
                        inside(*width, range.min_width, range.max_width, range.step_width)
                            && inside(*height, range.min_height, range.max_height, range.step_height)
                    })
                    .collect();
                if sizes.is_empty() {
                    sizes.push((range.max_width, range.max_height));
                }
                sizes
            }
        })
        .collect()
}

fn rates(device: &Device, fourcc: FourCC, width: u32, height: u32) -> Vec<u32> {
    let mut rates: Vec<u32> = device
        .enum_frameintervals(fourcc, width, height)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|interval| match interval.interval {
            // an interval is the inverse of a rate
            FrameIntervalEnum::Discrete(time) => time.denominator.checked_div(time.numerator).into_iter().collect(),
            FrameIntervalEnum::Stepwise(range) => STEPWISE_RATES
                .into_iter()
                .filter(|rate| {
                    u64::from(*rate) * u64::from(range.min.numerator) <= u64::from(range.min.denominator)
                        && u64::from(*rate) * u64::from(range.max.numerator) >= u64::from(range.max.denominator)
                })
                .collect::<Vec<_>>(),
        })
        .collect();
    if rates.is_empty() {
        rates.push(30);
    }
    rates
}

/// What a camera offers, each mode with the best encoding that delivers it.
fn offers(path: &Path) -> Vec<(CameraMode, [u8; 4])> {
    let Ok(device) = Device::with_path(path) else { return Vec::new() };
    let mut all: Vec<(CameraMode, usize)> = Vec::new();
    for found in device.enum_formats().unwrap_or_default() {
        let Some(rank) = FOURCCS.iter().position(|known| *known == found.fourcc.repr) else { continue };
        for (width, height) in sizes(&device, found.fourcc) {
            for fps in rates(&device, found.fourcc, width, height) {
                all.push((CameraMode { width, height, fps }, rank));
            }
        }
    }
    all.sort_unstable();
    all.dedup_by_key(|(mode, _)| *mode);
    all.into_iter().map(|(mode, rank)| (mode, FOURCCS[rank])).collect()
}

pub struct V4lCameras;

impl Cameras for V4lCameras {
    fn all(&self) -> Vec<CameraInfo> {
        devices().into_iter().map(|(id, _, name)| CameraInfo { id, name }).collect()
    }

    fn modes(&self, id: &str) -> PortResult<Vec<CameraMode>> {
        let (_, path, _) = devices()
            .into_iter()
            .find(|(known, ..)| known == id)
            .ok_or_else(|| PortError::failed("camera", "it is not connected"))?;
        Ok(offers(&path).into_iter().map(|(mode, _)| mode).collect())
    }

    fn open(&self, id: Option<&str>, mode: Option<CameraMode>) -> Arc<dyn Camera> {
        let camera = Arc::new(OpenCamera {
            state: Mutex::new(CameraState::Starting),
            newest: Mutex::default(),
            device: Mutex::default(),
            count: AtomicU64::new(0),
        });
        let (held, id) = (Arc::downgrade(&camera), id.map(str::to_owned));
        std::thread::spawn(move || keep_running(&held, id.as_deref(), mode));
        camera
    }
}

struct OpenCamera {
    state: Mutex<CameraState>,
    newest: Mutex<Option<(u64, Arc<Bitmap>)>>,
    /// The device that runs now, for its settings.
    device: Mutex<Option<PathBuf>>,
    count: AtomicU64,
}

/// The pipeline that reads one mode of one camera into the newest picture.
fn start(path: &Path, mode: CameraMode, fourcc: [u8; 4], camera: &Weak<OpenCamera>) -> Result<Line, Fault> {
    let format = match &fourcc {
        b"MJPG" => "image/jpeg".to_owned(),
        b"YUYV" => "video/x-raw,format=YUY2".to_owned(),
        other => format!("video/x-raw,format={}", String::from_utf8_lossy(other)),
    };
    let line = Line::new(&format!(
        "v4l2src name=camera ! {format},width={},height={},framerate={}/1 ! decodebin ! videoconvert ! video/x-raw,format=BGRx ! appsink name=faces max-buffers=1 drop=true sync=false",
        mode.width, mode.height, mode.fps
    ))?;
    line.set("camera", "device", &path.display().to_string())?;
    let held = camera.clone();
    let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
        if let (Some(camera), Some(face)) = (held.upgrade(), picture(&sample)) {
            let number = camera.count.fetch_add(1, Ordering::Relaxed) + 1;
            *lock(&camera.newest) = Some((number, Arc::new(face)));
        }
        Ok(gst::FlowSuccess::Ok)
    });
    line.sink("faces")?.set_callbacks(callbacks.build());
    line.state(gst::State::Playing)?;
    Ok(line)
}

/// Why a camera did not start, as far as its words tell.
fn state_of(why: &str) -> CameraState {
    let why = why.to_lowercase();
    if why.contains("busy") {
        CameraState::Busy
    } else if why.contains("permission") {
        CameraState::Forbidden
    } else {
        CameraState::Failed
    }
}

/// Runs for as long as somebody holds the camera: starts it, counts its pictures and looks for it when it is gone.
fn keep_running(camera: &Weak<OpenCamera>, id: Option<&str>, wanted: Option<CameraMode>) {
    let mut running: Option<(Line, CameraMode, Instant, u64)> = None;
    while let Some(held) = camera.upgrade() {
        match &mut running {
            None => {
                let found = devices().into_iter().find(|(known, ..)| id.is_none_or(|id| id == known));
                let begun = found.ok_or(CameraState::Missing).and_then(|(_, path, _)| {
                    let offers = offers(&path);
                    let modes: Vec<CameraMode> = offers.iter().map(|(mode, _)| *mode).collect();
                    let mode = nearest(&modes, wanted).ok_or(CameraState::Failed)?;
                    let fourcc = offers.iter().find(|(m, _)| *m == mode).map_or(FOURCCS[0], |(_, f)| *f);
                    let line = start(&path, mode, fourcc, camera).map_err(|why| {
                        arrodes_core::log::note(format_args!("the camera does not start: {why}"));
                        state_of(&why.to_string())
                    })?;
                    *lock(&held.device) = Some(path);
                    Ok((line, mode, Instant::now(), held.count.load(Ordering::Relaxed)))
                });
                match begun {
                    Ok(begun) => running = Some(begun),
                    Err(state) => *lock(&held.state) = state,
                }
            }
            Some((line, mode, since, seen)) => {
                if let Some(fault) = line.fault() {
                    arrodes_core::log::note(format_args!("the camera stopped: {fault}"));
                    *lock(&held.state) = state_of(&fault.to_string());
                    running = None;
                } else if since.elapsed() >= AGAIN {
                    let count = held.count.load(Ordering::Relaxed);
                    let arriving = u32::try_from((count - *seen) / since.elapsed().as_secs().max(1)).unwrap_or(0);
                    if count > 0 {
                        *lock(&held.state) = CameraState::Running { mode: *mode, arriving };
                    }
                    (*since, *seen) = (Instant::now(), count);
                }
            }
        }
        drop(held);
        std::thread::sleep(if running.is_some() { Duration::from_millis(200) } else { AGAIN });
    }
}

fn whole(value: &Value) -> i64 {
    match value {
        Value::Integer(value) => *value,
        Value::Boolean(on) => i64::from(*on),
        _ => 0,
    }
}

fn small(value: i64) -> i32 {
    i32::try_from(value.clamp(i32::MIN.into(), i32::MAX.into())).unwrap_or(0)
}

impl OpenCamera {
    fn device(&self) -> PortResult<Device> {
        let path = lock(&self.device).clone().ok_or_else(|| PortError::failed("camera", "it does not run"))?;
        Device::with_path(path).map_err(|e| PortError::failed("camera", e))
    }

    fn write(device: &Device, id: u32, value: Value) -> PortResult<()> {
        device.set_control(Written { id, value }).map_err(|e| PortError::failed("camera", e))
    }

    /// Lets the camera set something by itself, or takes it over.
    fn switch(device: &Device, automatic: u32, on: bool) -> PortResult<()> {
        let value = if automatic == AUTO_EXPOSURE {
            Value::Integer(if on { EXPOSURE_BY_CAMERA } else { EXPOSURE_BY_HAND })
        } else {
            Value::Boolean(on)
        };
        Self::write(device, automatic, value)
    }
}

impl Camera for OpenCamera {
    fn state(&self) -> CameraState {
        *lock(&self.state)
    }

    fn newest(&self) -> Option<(u64, Arc<Bitmap>)> {
        lock(&self.newest).clone()
    }

    fn controls(&self) -> Vec<ControlRange> {
        let Ok(device) = self.device() else { return Vec::new() };
        let listed = device.query_controls().unwrap_or_default();
        let read = |id| device.control(id).ok().map(|control| whole(&control.value));
        CONTROLS
            .into_iter()
            .filter_map(|(control, id, automatic)| {
                let about = listed.iter().find(|c| c.id == id && !c.flags.contains(ControlFlags::DISABLED))?;
                let automatic = automatic.and_then(|auto| {
                    let now = read(auto)?;
                    Some(if auto == AUTO_EXPOSURE { now != EXPOSURE_BY_HAND } else { now != 0 })
                });
                Some(ControlRange {
                    control,
                    least: small(about.minimum),
                    most: small(about.maximum),
                    step: small(i64::try_from(about.step).unwrap_or(1)),
                    usual: small(about.default),
                    now: small(read(id)?),
                    automatic,
                })
            })
            .collect()
    }

    fn set(&self, control: Control, value: Option<i32>) -> PortResult<()> {
        let device = self.device()?;
        let (_, id, automatic) = CONTROLS.into_iter().find(|(c, ..)| *c == control).ok_or(PortError::Unsupported)?;
        match (value, automatic) {
            (None, Some(auto)) => Self::switch(&device, auto, true),
            (None, None) => {
                let usual = self.controls().into_iter().find(|range| range.control == control);
                let usual = usual.ok_or(PortError::Unsupported)?.usual;
                Self::write(&device, id, Value::Integer(usual.into()))
            }
            (Some(value), automatic) => {
                if let Some(auto) = automatic {
                    // a camera that has no such switch refuses it, and the value is set all the same
                    let _ = Self::switch(&device, auto, false);
                }
                Self::write(&device, id, Value::Integer(value.into()))
            }
        }
    }

    fn set_flicker(&self, flicker: Flicker) -> PortResult<()> {
        let choice = match flicker {
            Flicker::Hz50 => 1,
            Flicker::Hz60 => 2,
        };
        Self::write(&self.device()?, POWER_LINE, Value::Integer(choice))
    }
}
