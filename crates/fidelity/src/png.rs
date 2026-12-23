//! Frames as PNG: written as 16-bit straight-alpha RGBA, read from 8- or 16-bit PNGs (so frames
//! rendered elsewhere, at either depth, compare with EffectCraft's).

use std::io::Cursor;

use effectcraft_raster::Image;
use image::{ImageBuffer, ImageFormat, Rgba};

/// The largest frame side read (a guard against hostile reference files).
pub const MAX_SIDE: u32 = 16_384;

/// A straight-alpha RGBA frame, every channel in `0..=1`.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<[f32; 4]>,
}

impl Frame {
    /// The frame premultiplied, as the renderer's images are (so colour under transparent
    /// pixels does not count as a difference).
    pub fn premultiplied_image(&self) -> Image {
        let data = self.data.iter().map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]).collect();
        Image { width: self.width, height: self.height, data }
    }
}

/// `img` (premultiplied, as the renderer gives it) as straight-alpha values clamped to `0..=1`.
/// Values above 1 (over-range light at 32 bpc) are clipped, as an 8 or 16 bpc PNG of the same
/// frame would clip them.
pub fn straight(img: &Image) -> Frame {
    let data = img
        .data
        .iter()
        .map(|p| {
            let a = p[3].clamp(0.0, 1.0);
            let inv = if p[3] > 0.0 { 1.0 / p[3] } else { 0.0 };
            [(p[0] * inv).clamp(0.0, 1.0), (p[1] * inv).clamp(0.0, 1.0), (p[2] * inv).clamp(0.0, 1.0), a]
        })
        .map(|p| p.map(|c| if c.is_finite() { c } else { 0.0 }))
        .collect();
    Frame { width: img.width, height: img.height, data }
}

/// `frame` as a 16-bit RGBA PNG.
///
/// # Errors
/// The encoder fails (it does not for a well-formed frame).
pub fn encode16(frame: &Frame) -> Result<Vec<u8>, String> {
    let raw: Vec<u16> = frame.data.iter().flat_map(|p| p.map(|c| (c * 65_535.0 + 0.5) as u16)).collect();
    let buf: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_raw(frame.width, frame.height, raw).ok_or("the frame's size does not match its pixels")?;
    let mut out = Cursor::new(Vec::new());
    buf.write_to(&mut out, ImageFormat::Png).map_err(|e| format!("PNG encoding: {e}"))?;
    Ok(out.into_inner())
}

/// A PNG (8 or 16 bits, any colour type) as a straight-alpha frame.
///
/// # Errors
/// Not a PNG, or larger than [`MAX_SIDE`] on a side.
pub fn decode(bytes: &[u8]) -> Result<Frame, String> {
    let img = image::load_from_memory_with_format(bytes, ImageFormat::Png).map_err(|e| format!("not a readable PNG: {e}"))?;
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        return Err(format!("{}x{} is larger than {MAX_SIDE} pixels on a side", img.width(), img.height()));
    }
    let f = img.to_rgba32f();
    let (width, height) = f.dimensions();
    let data = f.pixels().map(|p| p.0.map(|c| if c.is_finite() { c.clamp(0.0, 1.0) } else { 0.0 })).collect();
    Ok(Frame { width, height, data })
}
