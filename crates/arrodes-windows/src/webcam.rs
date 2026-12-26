//! The webcam, read whenever a picture is needed.

use arrodes_core::bitmap::Bitmap;
use windows::core::Result;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, StreamingCaptureMode,
};
use windows::Storage::Streams::{Buffer, DataReader};

/// An open webcam; dropping it switches the camera off.
pub struct Webcam {
    camera: MediaCapture,
    reader: MediaFrameReader,
    last: Option<Bitmap>,
}

impl Webcam {
    /// `None` when there is no camera. It waits for the camera to start, so never call it from the interface.
    pub fn open() -> Result<Option<Self>> {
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
        Ok(Some(Self { camera, reader, last: None }))
    }

    /// The newest picture, or the one before when the camera has no new one.
    pub fn picture(&mut self) -> Option<&Bitmap> {
        let new = self.reader.TryAcquireLatestFrame().and_then(|frame| {
            let picture = frame.VideoMediaFrame()?.SoftwareBitmap()?;
            to_bitmap(&SoftwareBitmap::ConvertWithAlpha(
                &picture,
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
            )?)
        });
        if let Ok(Some(picture)) = new {
            self.last = Some(picture);
        }
        self.last.as_ref()
    }
}

impl Drop for Webcam {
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
