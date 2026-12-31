//! Brings a part of a picture from the graphics card into the memory. A screen of many points is a lot to carry: the place it is
//! carried through is made once, and all processors carry it.

use rayon::prelude::*;
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows_capture::frame::Frame;

/// Bytes of one point.
const POINT: usize = 4;
/// Rows that one processor carries at a time.
const ROWS: usize = 64;

/// The part that is wanted: left, top, width and height.
pub type Part = (u32, u32, u32, u32);

/// The place of the last picture; the next one mostly has the same size.
#[derive(Default)]
pub struct Fetch {
    place: Option<(ID3D11Texture2D, (u32, u32, DXGI_FORMAT))>,
}

impl Fetch {
    /// The points of the part, upper row first and without gaps between the rows.
    pub fn part(&mut self, frame: &Frame<'_>, (left, top, width, height): Part) -> Result<Vec<u8>> {
        let place = self.place(frame, (width, height, frame.desc().Format))?;
        let wanted = D3D11_BOX { left, top, front: 0, right: left + width, bottom: top + height, back: 1 };
        let (context, mut seen) = (frame.device_context(), D3D11_MAPPED_SUBRESOURCE::default());
        // SAFETY: both textures and the box live for the calls. What is mapped is given back below, after it was copied.
        unsafe {
            context.CopySubresourceRegion(&place, 0, 0, 0, 0, frame.as_raw_texture(), 0, Some(&raw const wanted));
            context.Map(&place, 0, D3D11_MAP_READ, 0, Some(&raw mut seen))?;
        }
        let (row, pitch) = (width as usize * POINT, seen.RowPitch as usize);
        let whole = pitch * (height as usize).saturating_sub(1) + row;
        let copied = if seen.pData.is_null() || row == 0 || height == 0 {
            Err(Error::from(E_POINTER))
        } else {
            // SAFETY: Windows has mapped so many bytes, and they are only read until it takes them back.
            let from = unsafe { std::slice::from_raw_parts(seen.pData.cast::<u8>(), whole) };
            Ok(without_gaps(from, pitch, row, height as usize))
        };
        // SAFETY: it was mapped above, and nothing points into it any more.
        unsafe { context.Unmap(&place, 0) };
        copied
    }

    fn place(&mut self, frame: &Frame<'_>, wanted: (u32, u32, DXGI_FORMAT)) -> Result<ID3D11Texture2D> {
        if let Some((place, _)) = self.place.as_ref().filter(|(_, size)| *size == wanted) {
            return Ok(place.clone());
        }
        let about = D3D11_TEXTURE2D_DESC {
            Width: wanted.0,
            Height: wanted.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: wanted.2,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
            ..Default::default()
        };
        let mut made = None;
        // SAFETY: the description and the answer live for the call.
        unsafe { frame.device().CreateTexture2D(&raw const about, None, Some(&raw mut made)) }?;
        let made = made.ok_or_else(|| Error::from(E_POINTER))?;
        self.place = Some((made.clone(), wanted));
        Ok(made)
    }
}

/// Rows of `row` bytes that begin every `pitch` bytes, one right after the other.
fn without_gaps(from: &[u8], pitch: usize, row: usize, rows: usize) -> Vec<u8> {
    let mut whole = vec![0; row * rows];
    whole.par_chunks_mut(row * ROWS).zip(from.par_chunks(pitch * ROWS)).for_each(|(to, from)| {
        for (to, from) in to.chunks_exact_mut(row).zip(from.chunks(pitch)) {
            to.copy_from_slice(&from[..row]);
        }
    });
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gaps_between_the_rows_are_left_out() {
        let (row, pitch, rows) = (8, 12, ROWS * 2 + 5);
        let from: Vec<u8> = (0..pitch * (rows - 1) + row)
            .map(|at| if at % pitch < row { u8::try_from(at / pitch % 200).unwrap() } else { 255 })
            .collect();
        let whole = without_gaps(&from, pitch, row, rows);
        assert_eq!(whole.len(), row * rows);
        assert!(whole.iter().enumerate().all(|(at, byte)| usize::from(*byte) == at / row % 200));
    }
}
