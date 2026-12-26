//! The webcam. It is opened and read on a thread of its own: that takes seconds, and the camera belongs to one thread.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use arrodes_core::bitmap::Bitmap;
use windows::core::Result;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, StreamingCaptureMode,
};
use windows::Storage::Streams::{Buffer, DataReader};

/// How often the camera is asked for a new picture.
const LOOK: Duration = Duration::from_millis(33);

/// The newest picture of the webcam; dropping it switches the camera off.
pub struct Webcam(Arc<Mutex<Option<Bitmap>>>);

impl Webcam {
    /// Returns at once; pictures come when the camera has started. `tell` hears why there are none.
    pub fn open(tell: impl FnOnce(String) + Send + 'static) -> Self {
        let newest = Arc::new(Mutex::new(None));
        let place = Arc::downgrade(&newest);
        std::thread::spawn(move || {
            let mut camera = match Camera::open() {
                Ok(Some(camera)) => camera,
                Ok(None) => return tell("webcam: no camera".into()),
                Err(error) => return tell(format!("webcam: {error}")),
            };
            // the place is gone as soon as nobody wants the pictures
            while let Some(place) = place.upgrade() {
                if let Some(picture) = camera.picture() {
                    *place.lock().unwrap_or_else(PoisonError::into_inner) = Some(picture);
                }
                drop(place);
                std::thread::sleep(LOOK);
            }
        });
        Self(newest)
    }

    /// The newest picture, made to fit; `None` until there is one.
    pub fn fitted(&self, width: u32, height: u32) -> Option<Bitmap> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|picture| picture.fitted(width, height))
    }
}

/// The open camera.
struct Camera {
    camera: MediaCapture,
    reader: MediaFrameReader,
}

impl Camera {
    /// `None` when there is no camera. It waits for the camera to start.
    fn open() -> Result<Option<Self>> {
        let wish = MediaCaptureInitializationSettings::new()?;
        wish.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        wish.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let camera = MediaCapture::new()?;
        camera.InitializeWithSettingsAsync(&wish)?.join()?;
        let color = camera.FrameSources()?.into_iter().find_map(|pair| {
            let source = pair.Value().ok()?;
            (source.Info().ok()?.SourceKind().ok()? == MediaFrameSourceKind::Color).then_some(source)
        });
        let Some(source) = color else { return Ok(None) };
        let reader = camera.CreateFrameReaderAsync(&source)?.join()?;
        reader.StartAsync()?.join()?;
        Ok(Some(Self { camera, reader }))
    }

    /// A picture that was not read before.
    fn picture(&mut self) -> Option<Bitmap> {
        let new = self.reader.TryAcquireLatestFrame().and_then(|frame| {
            let picture = frame.VideoMediaFrame()?.SoftwareBitmap()?;
            to_bitmap(&SoftwareBitmap::ConvertWithAlpha(
                &picture,
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
            )?)
        });
        new.ok().flatten()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        if let Ok(stopping) = self.reader.StopAsync() {
            let _ = stopping.join();
        }
        let _ = self.camera.Close();
    }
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
