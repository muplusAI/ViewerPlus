// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! HEIC/HEIF through the operating system's own codecs (FR-FMT-02).
//!
//! HEVC is covered by patents, so ViewerPlus ships no HEVC decoder of its
//! own: Windows uses WIC with the HEIF/HEVC extensions from the Microsoft
//! Store, macOS uses ImageIO. Linux support (system libheif) comes later.

use image::RgbaImage;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// What went wrong opening a HEIC file.
#[derive(Debug)]
pub enum HeifError {
    /// The operating system has no codec for it (FR-FMT-03).
    CodecMissing,
    /// This platform has no HEIC support in this version.
    Unsupported,
    Failed(String),
}

/// A decoded HEIC image. When the OS already converted it to sRGB, `icc` is
/// `None`.
pub struct HeifImage {
    pub rgba: RgbaImage,
    pub icc: Option<Vec<u8>>,
}

pub fn decode_heif(path: &std::path::Path) -> Result<HeifImage, HeifError> {
    #[cfg(windows)]
    return windows::decode(path);
    #[cfg(target_os = "macos")]
    return macos::decode(path);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Err(HeifError::Unsupported)
    }
}

/// Undoes premultiplied alpha in place.
#[allow(dead_code)]
pub(crate) fn demultiply(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn demultiply_half_alpha() {
        let mut px = [64, 0, 128, 128, 10, 20, 30, 255, 5, 5, 5, 0];
        super::demultiply(&mut px);
        assert_eq!(px, [128, 0, 255, 128, 10, 20, 30, 255, 5, 5, 5, 0]);
    }
}
