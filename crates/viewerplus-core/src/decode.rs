// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Decoding files into RGBA8 pyramids.
//!
//! The spike uses the `image` crate for every format. Format-specific decoders
//! (libavif + dav1d, jxl-rs, resvg, OS codecs for HEIC) are added after the UI
//! decision, as described in the tooling document.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use image::{ImageReader, Limits};

use crate::pyramid::Pyramid;

/// A decoded image, ready for display.
#[derive(Debug)]
pub struct LoadedImage {
    pub path: PathBuf,
    /// Short format name such as `JPEG`.
    pub format: String,
    pub file_size: u64,
    pub pyramid: Pyramid,
    pub decode_time: Duration,
    pub pyramid_time: Duration,
}

impl LoadedImage {
    pub fn width(&self) -> u32 {
        self.pyramid.width()
    }

    pub fn height(&self) -> u32 {
        self.pyramid.height()
    }
}

#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    UnknownFormat,
    Image(image::ImageError),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Io(e) => write!(f, "파일을 읽을 수 없습니다 / Cannot read file: {e}"),
            DecodeError::UnknownFormat => {
                write!(f, "지원하지 않는 형식입니다 / Unsupported format")
            }
            DecodeError::Image(e) => write!(f, "이미지를 해석할 수 없습니다 / Cannot decode image: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Largest single allocation the decoder may make (4 GiB covers ~1 gigapixel RGBA).
const MAX_ALLOC: u64 = 4 * 1024 * 1024 * 1024;

/// Decodes `path` and builds its mip pyramid.
pub fn load_image(path: &Path) -> Result<LoadedImage, DecodeError> {
    let file_size = std::fs::metadata(path).map_err(DecodeError::Io)?.len();
    let started = Instant::now();
    let mut reader =
        ImageReader::open(path).map_err(DecodeError::Io)?.with_guessed_format().map_err(DecodeError::Io)?;
    let format = reader.format().ok_or(DecodeError::UnknownFormat)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let decoded = reader.decode().map_err(DecodeError::Image)?;
    let rgba = decoded.into_rgba8();
    let decode_time = started.elapsed();

    let started = Instant::now();
    let pyramid = Pyramid::build(rgba);
    let pyramid_time = started.elapsed();

    Ok(LoadedImage {
        path: path.to_path_buf(),
        format: format!("{format:?}").to_uppercase(),
        file_size,
        pyramid,
        decode_time,
        pyramid_time,
    })
}
