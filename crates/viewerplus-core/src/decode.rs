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

use image::{DynamicImage, ImageDecoder, ImageReader, Limits};

use crate::color::{self, ColorInfo, DisplayProfile};

use crate::pyramid::Pyramid;

/// A decoded image, ready for display.
#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub path: PathBuf,
    /// Short format name such as `JPEG`.
    pub format: String,
    pub file_size: u64,
    pub pyramid: Pyramid,
    /// How colour management treated the image.
    pub color: ColorInfo,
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
    Raw(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Io(e) => write!(f, "파일을 읽을 수 없습니다 / Cannot read file: {e}"),
            DecodeError::UnknownFormat => {
                write!(f, "지원하지 않는 형식입니다 / Unsupported format")
            }
            DecodeError::Image(e) => write!(f, "이미지를 해석할 수 없습니다 / Cannot decode image: {e}"),
            DecodeError::Raw(e) => write!(f, "RAW 파일을 열 수 없습니다 / Cannot open RAW file: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Largest single allocation the decoder may make (4 GiB covers ~1 gigapixel RGBA).
const MAX_ALLOC: u64 = 4 * 1024 * 1024 * 1024;
const MAX_SIDE: u32 = 65_535;

/// Decodes `path` and builds its mip pyramid.
pub fn load_image(path: &Path, display: Option<&DisplayProfile>) -> Result<LoadedImage, DecodeError> {
    let file_size = std::fs::metadata(path).map_err(DecodeError::Io)?.len();
    let started = Instant::now();
    if crate::raw::is_raw(path) {
        let (decoded, kind) = crate::raw::decode_raw(path).map_err(DecodeError::Raw)?;
        let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        let note = match kind {
            crate::raw::RawSourceKind::EmbeddedPreview => "내장 미리보기",
            crate::raw::RawSourceKind::Developed => "현상",
        };
        let mut rgba = decoded.into_rgba8();
        let color = color::convert(&mut rgba, None, display);
        return Ok(finish(path, format!("RAW {ext} ({note})"), file_size, rgba, color, started));
    }
    let mut reader =
        ImageReader::open(path).map_err(DecodeError::Io)?.with_guessed_format().map_err(DecodeError::Io)?;
    let format = reader.format().ok_or(DecodeError::UnknownFormat)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    // Decompression-bomb guard (NFR-SEC-03): refuse absurd dimensions before
    // allocating. 65,535 px per side covers every real camera and scan.
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(DecodeError::Image)?;
    // Both are optional extras: a broken ICC or EXIF block must not stop the image from opening.
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().ok();
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(DecodeError::Image)?;
    if let Some(o) = orientation {
        decoded.apply_orientation(o);
    }
    let mut rgba = decoded.into_rgba8();
    let color = color::convert(&mut rgba, icc.as_deref(), display);
    Ok(finish(path, format!("{format:?}").to_uppercase(), file_size, rgba, color, started))
}

fn finish(
    path: &Path,
    format: String,
    file_size: u64,
    rgba: image::RgbaImage,
    color: ColorInfo,
    started: Instant,
) -> LoadedImage {
    let decode_time = started.elapsed();
    let started = Instant::now();
    let pyramid = Pyramid::build(rgba);
    let pyramid_time = started.elapsed();
    LoadedImage { path: path.to_path_buf(), format, file_size, pyramid, color, decode_time, pyramid_time }
}
