//! The cameras of the machine, through the media functions of Windows. Each open camera has a thread of its own: opening takes
//! seconds, and a camera that is unplugged is waited for.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{
    nearest, Camera, CameraInfo, CameraMode, CameraState, Cameras, Control, ControlRange, Flicker,
};
use arrodes_core::port::{PortError, PortResult};
use windows::core::{Error, Result, HSTRING};
use windows::Devices::Enumeration::{DeviceClass, DeviceInformation};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameFormat, MediaFrameReader, MediaFrameSource, MediaFrameSourceKind};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, PowerlineFrequency,
    StreamingCaptureMode,
};
use windows::Media::Devices::{MediaDeviceControl, VideoDeviceController};
use windows::Storage::Streams::{Buffer, DataReader};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::{
    MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
};

/// How often the camera is asked for a new picture: faster than any of them sends.
const LOOK: Duration = Duration::from_millis(8);
/// A camera that has sent nothing for this long has stopped, or was unplugged.
const DEAD: Duration = Duration::from_secs(4);
/// How often a camera that is not there, or that another program has, is tried again.
const AGAIN: Duration = Duration::from_secs(2);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct WindowsCameras;

impl Cameras for WindowsCameras {
    fn all(&self) -> Vec<CameraInfo> {
        let all = || -> Result<Vec<CameraInfo>> {
            let found = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?.join()?;
            let about = |device: DeviceInformation| {
                Ok(CameraInfo { id: device.Id()?.to_string(), name: device.Name()?.to_string() })
            };
            found.into_iter().map(about).collect()
        };
        all().unwrap_or_default()
    }

    fn modes(&self, id: &str) -> PortResult<Vec<CameraMode>> {
        let modes = || -> Result<Vec<CameraMode>> {
            let Some(open) = Open::new(Some(id), None)? else { return Ok(Vec::new()) };
            let mut modes: Vec<CameraMode> = formats(&open.source)?.into_iter().map(|(mode, _)| mode).collect();
            modes.sort_unstable_by(|a, b| b.cmp(a));
            modes.dedup();
            Ok(modes)
        };
        modes().map_err(|e| PortError::failed("camera", e))
    }

    fn open(&self, id: Option<&str>, mode: Option<CameraMode>) -> Arc<dyn Camera> {
        let (wishes, heard) = channel();
        let camera = Arc::new(WindowsCamera { shared: Mutex::default(), wishes: Mutex::new(wishes) });
        let (weak, id) = (Arc::downgrade(&camera), id.map(str::to_owned));
        std::thread::spawn(move || run(&weak, id.as_deref(), mode, &heard));
        camera
    }
}

struct Shared {
    state: CameraState,
    newest: Option<(u64, Arc<Bitmap>)>,
    controls: Vec<ControlRange>,
}

impl Default for Shared {
    fn default() -> Self {
        Self { state: CameraState::Starting, newest: None, controls: Vec::new() }
    }
}

enum Wish {
    Set(Control, Option<i32>),
    Flicker(Flicker),
}

struct WindowsCamera {
    shared: Mutex<Shared>,
    /// The camera belongs to its thread, which does what is wished for.
    wishes: Mutex<Sender<Wish>>,
}

impl WindowsCamera {
    fn wish(&self, wish: Wish) -> PortResult<()> {
        lock(&self.wishes).send(wish).map_err(|e| PortError::failed("camera", e))
    }
}

impl Camera for WindowsCamera {
    fn state(&self) -> CameraState {
        lock(&self.shared).state
    }

    fn newest(&self) -> Option<(u64, Arc<Bitmap>)> {
        lock(&self.shared).newest.clone()
    }

    fn controls(&self) -> Vec<ControlRange> {
        lock(&self.shared).controls.clone()
    }

    fn set(&self, control: Control, value: Option<i32>) -> PortResult<()> {
        // told at once, so that a slider does not jump back until the camera has answered
        if let Some(range) = lock(&self.shared).controls.iter_mut().find(|range| range.control == control) {
            range.now = value.unwrap_or(range.now);
            range.automatic = range.automatic.map(|_| value.is_none());
        }
        self.wish(Wish::Set(control, value))
    }

    fn set_flicker(&self, flicker: Flicker) -> PortResult<()> {
        self.wish(Wish::Flicker(flicker))
    }
}

/// Opens the camera and reads it until nobody holds it any more. What was wished for is done again whenever it is opened again.
fn run(camera: &Weak<WindowsCamera>, id: Option<&str>, mode: Option<CameraMode>, wishes: &Receiver<Wish>) {
    let mut number = 0;
    let (mut set, mut flicker): (Vec<(Control, Option<i32>)>, Option<Flicker>) = (Vec::new(), None);
    loop {
        let opened = Open::new(id, Some(mode));
        let Some(shared) = camera.upgrade() else { return };
        let mut open = match opened {
            Ok(Some(open)) => open,
            other => {
                let state = other.err().map_or(CameraState::Missing, |error| fault(&error));
                let mut now = lock(&shared.shared);
                (now.state, now.newest) = (state, None);
                drop(now);
                drop(shared);
                std::thread::sleep(AGAIN);
                continue;
            }
        };
        for (control, value) in &set {
            let _ = open.set(*control, *value);
        }
        if let Some(flicker) = flicker {
            let _ = open.set_flicker(flicker);
        }
        let controls = open.controls();
        lock(&shared.shared).controls = controls;
        drop(shared);
        let (mut last, mut counted, mut since, mut arriving) = (Instant::now(), 0, Instant::now(), open.mode.fps);
        loop {
            let Some(shared) = camera.upgrade() else { return };
            while let Ok(wish) = wishes.try_recv() {
                match wish {
                    Wish::Set(control, value) => {
                        let _ = open.set(control, value);
                        set.retain(|(other, _)| *other != control);
                        set.push((control, value));
                    }
                    Wish::Flicker(wanted) => {
                        let _ = open.set_flicker(wanted);
                        flicker = Some(wanted);
                    }
                }
            }
            if let Some(picture) = open.picture() {
                (last, number, counted) = (Instant::now(), number + 1, counted + 1);
                if since.elapsed() >= Duration::from_secs(1) {
                    let millis = u64::try_from(since.elapsed().as_millis()).unwrap_or(1).max(1);
                    arriving = u32::try_from((counted * 1000 + millis / 2) / millis).unwrap_or_default();
                    (counted, since) = (0, Instant::now());
                }
                let mut now = lock(&shared.shared);
                now.newest = Some((number, Arc::new(picture)));
                now.state = CameraState::Running { mode: open.mode, arriving };
            } else if last.elapsed() > DEAD {
                // a face that stands still would look as if it were live
                let mut now = lock(&shared.shared);
                (now.newest, now.state) = (None, CameraState::Missing);
                break;
            }
            drop(shared);
            std::thread::sleep(LOOK);
        }
    }
}

fn fault(error: &Error) -> CameraState {
    let code = error.code();
    arrodes_core::log::note(format_args!("the camera cannot be used: {error}"));
    if code == E_ACCESSDENIED {
        CameraState::Forbidden
    } else if code == MF_E_HW_MFT_FAILED_START_STREAMING || code == MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED {
        CameraState::Busy
    } else if code == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED {
        CameraState::Missing
    } else {
        CameraState::Failed
    }
}

/// What a camera offers, each with the format of Windows behind it.
fn formats(source: &MediaFrameSource) -> Result<Vec<(CameraMode, MediaFrameFormat)>> {
    let mut all = Vec::new();
    for format in source.SupportedFormats()? {
        let (video, rate) = (format.VideoFormat()?, format.FrameRate()?);
        // 30000 / 1001 is meant to be 30
        let below = rate.Denominator()?.max(1);
        let fps = (rate.Numerator()? + below / 2) / below;
        all.push((CameraMode { width: video.Width()?, height: video.Height()?, fps }, format));
    }
    Ok(all)
}

/// The open camera.
struct Open {
    camera: MediaCapture,
    source: MediaFrameSource,
    reader: Option<MediaFrameReader>,
    mode: CameraMode,
}

impl Open {
    /// `None` when there is no such camera. With `mode` it is started, and this waits for it.
    fn new(id: Option<&str>, mode: Option<Option<CameraMode>>) -> Result<Option<Self>> {
        let wish = MediaCaptureInitializationSettings::new()?;
        wish.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        wish.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let cameras = WindowsCameras.all();
        let known = id.filter(|id| cameras.iter().any(|camera| camera.id == *id));
        if cameras.is_empty() || id.is_some() && known.is_none() {
            return Ok(None);
        }
        if let Some(id) = known {
            wish.SetVideoDeviceId(&HSTRING::from(id))?;
        }
        let camera = MediaCapture::new()?;
        camera.InitializeWithSettingsAsync(&wish)?.join()?;
        let color = camera.FrameSources()?.into_iter().find_map(|pair| {
            let source = pair.Value().ok()?;
            (source.Info().ok()?.SourceKind().ok()? == MediaFrameSourceKind::Color).then_some(source)
        });
        let Some(source) = color else { return Ok(None) };
        let none = CameraMode { width: 0, height: 0, fps: 0 };
        let mut open = Self { camera, source, reader: None, mode: none };
        if let Some(mode) = mode {
            open.start(mode)?;
        }
        Ok(Some(open))
    }

    fn start(&mut self, wanted: Option<CameraMode>) -> Result<()> {
        let all = formats(&self.source)?;
        let modes: Vec<CameraMode> = all.iter().map(|(mode, _)| *mode).collect();
        if let Some(mode) = nearest(&modes, wanted) {
            // the format the camera comes with still works when it takes no other
            if let Some((_, format)) = all.iter().find(|(offered, _)| *offered == mode) {
                let _ = self.source.SetFormatAsync(format).and_then(|setting| setting.join());
            }
            self.mode = mode;
        }
        let reader = self.camera.CreateFrameReaderAsync(&self.source)?.join()?;
        reader.StartAsync()?.join()?;
        self.reader = Some(reader);
        Ok(())
    }

    /// A picture that was not read before.
    fn picture(&self) -> Option<Bitmap> {
        let new = self.reader.as_ref()?.TryAcquireLatestFrame().and_then(|frame| {
            let picture = frame.VideoMediaFrame()?.SoftwareBitmap()?;
            let bgra = SoftwareBitmap::ConvertWithAlpha(
                &picture,
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
            )?;
            to_bitmap(&bgra)
        });
        new.ok().flatten()
    }

    fn controller(&self) -> Result<VideoDeviceController> {
        self.camera.VideoDeviceController()
    }

    fn controls(&self) -> Vec<ControlRange> {
        const ALL: [Control; 8] = [
            Control::Brightness,
            Control::Contrast,
            Control::Hue,
            Control::Backlight,
            Control::WhiteBalance,
            Control::Exposure,
            Control::Focus,
            Control::Zoom,
        ];
        let Ok(controller) = self.controller() else { return Vec::new() };
        ALL.into_iter().filter_map(|control| range(&controller, control).ok().flatten()).collect()
    }

    fn set(&self, control: Control, value: Option<i32>) -> Result<()> {
        let Some(device) = device_control(&self.controller()?, control)? else { return Ok(()) };
        if let Some(value) = value {
            // most cameras ignore a value while they set it by themselves
            let _ = device.TrySetAuto(false);
            device.TrySetValue(value.into())?;
        } else {
            device.TrySetAuto(true)?;
        }
        Ok(())
    }

    fn set_flicker(&self, flicker: Flicker) -> Result<()> {
        let hertz = match flicker {
            Flicker::Hz50 => PowerlineFrequency::FiftyHertz,
            Flicker::Hz60 => PowerlineFrequency::SixtyHertz,
        };
        self.controller()?.TrySetPowerlineFrequency(hertz).map(|_| ())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(stopping) = self.reader.as_ref().and_then(|reader| reader.StopAsync().ok()) {
            let _ = stopping.join();
        }
        let _ = self.camera.Close();
    }
}

fn device_control(controller: &VideoDeviceController, control: Control) -> Result<Option<MediaDeviceControl>> {
    Ok(Some(match control {
        Control::Brightness => controller.Brightness()?,
        Control::Contrast => controller.Contrast()?,
        Control::Hue => controller.Hue()?,
        Control::Backlight => controller.BacklightCompensation()?,
        Control::WhiteBalance => controller.WhiteBalance()?,
        Control::Exposure => controller.Exposure()?,
        Control::Focus => controller.Focus()?,
        Control::Zoom => controller.Zoom()?,
        Control::Saturation | Control::Sharpness => return Ok(None),
    }))
}

/// How far something can be set; `None` when this camera cannot.
fn range(controller: &VideoDeviceController, control: Control) -> Result<Option<ControlRange>> {
    #[allow(clippy::cast_possible_truncation, reason = "cameras count in whole numbers of a few thousands")]
    let whole = |number: f64| number.round() as i32;
    let Some(device) = device_control(controller, control)? else { return Ok(None) };
    let able = device.Capabilities()?;
    if !able.Supported()? || able.Max()? <= able.Min()? {
        return Ok(None);
    }
    let (mut now, mut automatic) = (able.Default()?, false);
    let _ = device.TryGetValue(&mut now);
    let knows = able.AutoModeSupported()?;
    let _ = device.TryGetAuto(&mut automatic);
    Ok(Some(ControlRange {
        control,
        least: whole(able.Min()?),
        most: whole(able.Max()?),
        step: whole(able.Step()?).max(1),
        usual: whole(able.Default()?),
        now: whole(now),
        automatic: knows.then_some(automatic),
    }))
}

/// The pixels of a picture whose format is BGRA with 8 bits each.
pub fn to_bitmap(picture: &SoftwareBitmap) -> Result<Option<Bitmap>> {
    let size = (picture.PixelWidth()?.unsigned_abs(), picture.PixelHeight()?.unsigned_abs());
    let bytes = size.0 * size.1 * 4;
    let buffer = Buffer::Create(bytes)?;
    picture.CopyToBuffer(&buffer)?;
    let mut pixels = vec![0; bytes as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut pixels)?;
    Ok(Bitmap::new(size.0, size.1, pixels))
}
