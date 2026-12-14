// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Fast low-resolution previews of very large images (FR-OPEN-04,
//! NFR-PERF-04): something is on screen quickly while the full image decodes.
//!
//! JPEG supports decoding at 1/2, 1/4 or 1/8 size directly from the DCT
//! coefficients, which is several times faster than a full decode.

use std::io::BufReader;
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};

use crate::color::{self, DisplayProfile};
use crate::pyramid::Pyramid;

/// Only images above this many pixels get a preview; smaller ones decode
/// fast enough on their own.
pub const PREVIEW_MIN_PIXELS: u64 = 24_000_000;
/// Preview long side, roughly a full-screen image.
const PREVIEW_TARGET: u32 = 2048;

/// RAW previews smaller than this (long side) are not worth showing.
const RAW_PREVIEW_MIN: u32 = 640;

/// A preview and how much smaller it is than the full image.
pub struct Preview {
    pub pyramid: Pyramid,
    /// Full image size (after orientation), when known without decoding it.
    pub full_size: Option<(u32, u32)>,
}

/// Returns a quick preview for large baseline JPEGs and for RAW files with an
/// embedded preview, or `None`.
pub fn quick_preview(path: &Path, display: Option<&DisplayProfile>) -> Option<Preview> {
    if crate::raw::is_raw(path) {
        // RAW files can take seconds (developing, or a slow disk): show the
        // camera's embedded preview meanwhile. Embedded previews are sRGB.
        let mut rgba = crate::raw::raw_preview(path, RAW_PREVIEW_MIN)?.into_rgba8();
        color::convert(&mut rgba, None, display);
        return Some(Preview { pyramid: Pyramid::build(rgba), full_size: None });
    }
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(file));
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    if (w as u64) * (h as u64) < PREVIEW_MIN_PIXELS || info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
        return None;
    }
    let scale = (w.max(h) / PREVIEW_TARGET).clamp(1, 8);
    let (rw, rh) = ((w / scale).max(1) as u16, (h / scale).max(1) as u16);
    let (pw, ph) = decoder.scale(rw, rh).ok()?;
    let pixels = decoder.decode().ok()?;
    let rgb = RgbImage::from_raw(pw as u32, ph as u32, pixels)?;
    let mut image = DynamicImage::ImageRgb8(rgb);

    // Orientation and ICC profile come from the header only (cheap).
    let mut header = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let icc = header.icc_profile().ok().flatten();
    let mut full_size = (w, h);
    if let Ok(o) = header.orientation() {
        image.apply_orientation(o);
        if image.width() != pw as u32 {
            full_size = (h, w);
        }
    }
    let mut rgba = image.into_rgba8();
    color::convert(&mut rgba, icc.as_deref(), display);
    Some(Preview { pyramid: Pyramid::build(rgba), full_size: Some(full_size) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_jpeg_gets_no_preview() {
        let path = std::env::temp_dir().join(format!("viewerplus-small-{}.jpg", std::process::id()));
        RgbImage::new(64, 64).save(&path).unwrap();
        let preview = quick_preview(&path, None);
        let _ = std::fs::remove_file(&path);
        assert!(preview.is_none());
    }

    #[test]
    fn large_jpeg_gets_scaled_preview() {
        let path = std::env::temp_dir().join(format!("viewerplus-large-{}.jpg", std::process::id()));
        RgbImage::from_pixel(8000, 3200, image::Rgb([200, 100, 50])).save(&path).unwrap();
        let preview = quick_preview(&path, None);
        let _ = std::fs::remove_file(&path);
        let preview = preview.expect("25.6 MP JPEG should get a preview");
        assert_eq!(preview.full_size, Some((8000, 3200)));
        let (pw, ph) = preview.pyramid.level_sizes()[0];
        assert!((1000..=4000).contains(&pw), "preview width {pw}");
        assert!((pw as f32 / ph as f32 - 2.5).abs() < 0.05);
    }
}
