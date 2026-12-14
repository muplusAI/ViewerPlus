// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Decoding files into RGBA8 pyramids.
//!
//! Most formats go through the `image` crate (JPEG XL via jxl-oxide's hook).
//! AVIF (rav1d), SVG (resvg), camera RAW (rawler) and HEIC (the operating
//! system's codecs) have their own paths.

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
    /// Has more than one frame (GIF, APNG, WebP); see [`crate::anim`].
    pub animated: bool,
    /// View rotations and flips already applied to `pyramid`, in order, so
    /// they can be replayed on animation frames.
    pub transforms: Vec<crate::pyramid::Transform>,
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
    /// The operating system has no codec for this format (HEIC).
    CodecMissing(&'static str),
    /// This format is not supported on this operating system yet.
    PlatformUnsupported(&'static str),
    Other(String, String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Io(e) => write!(f, "Cannot read the file: {e}"),
            DecodeError::UnknownFormat => {
                write!(f, "Unsupported format")
            }
            DecodeError::Image(e) => write!(f, "Cannot decode the image: {e}"),
            DecodeError::Raw(e) => write!(f, "Cannot open the RAW file: {e}"),
            DecodeError::CodecMissing(format) => {
                write!(f, "This computer has no {format} codec. The file and Viewer+ are fine.")
            }
            DecodeError::PlatformUnsupported(format) => {
                write!(f, "{format} is not supported on this system yet.")
            }
            DecodeError::Other(format, e) => {
                write!(f, "Cannot open the {format} file: {e}")
            }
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
            crate::raw::RawSourceKind::EmbeddedPreview => "embedded preview",
            crate::raw::RawSourceKind::Developed => "developed",
        };
        let mut rgba = decoded.into_rgba8();
        let color = color::convert(&mut rgba, None, display);
        return Ok(finish(path, format!("RAW {ext} ({note})"), file_size, rgba, color, started));
    }
    if let Some(special) = crate::formats::sniff(path) {
        return load_special(path, special, file_size, display, started);
    }
    crate::formats::register_hooks();
    let mut reader =
        ImageReader::open(path).map_err(DecodeError::Io)?.with_guessed_format().map_err(DecodeError::Io)?;
    // Formats added through decoding hooks (JPEG XL) have no `ImageFormat`.
    let format_name = match reader.format() {
        Some(f) => format!("{f:?}").to_uppercase(),
        None => match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("jxl") => "JPEG XL".to_string(),
            _ => return Err(DecodeError::UnknownFormat),
        },
    };
    let is_png = reader.format() == Some(image::ImageFormat::Png);
    let animated = reader.format().is_some_and(crate::anim::might_animate) && crate::anim::is_animated(path);
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    // Decompression-bomb guard (NFR-SEC-03): refuse absurd dimensions before
    // allocating. 65,535 px per side covers every real camera and scan.
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(DecodeError::Image)?;
    // Both are optional extras: a broken ICC or EXIF block must not stop the image from opening.
    let mut icc = decoder.icc_profile().ok().flatten();
    if icc.is_none() && is_png {
        icc = png_head(path).and_then(|head| crate::cicp::png_color(&head));
    }
    let orientation = decoder.orientation().ok();
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(DecodeError::Image)?;
    if let Some(o) = orientation {
        decoded.apply_orientation(o);
    }
    let mut rgba = decoded.into_rgba8();
    let color = color::convert(&mut rgba, icc.as_deref(), display);
    let mut loaded = finish(path, format_name, file_size, rgba, color, started);
    loaded.animated = animated;
    Ok(loaded)
}

fn load_special(
    path: &Path,
    special: crate::formats::Special,
    file_size: u64,
    display: Option<&DisplayProfile>,
    started: Instant,
) -> Result<LoadedImage, DecodeError> {
    use crate::formats::Special;
    match special {
        Special::Avif => {
            let data = std::fs::read(path).map_err(DecodeError::Io)?;
            let mut rgba =
                crate::formats::decode_avif(&data).map_err(|e| DecodeError::Other("AVIF".into(), e))?;
            check_size(rgba.width(), rgba.height())?;
            let icc = crate::cicp::avif_color(&data);
            let color = color::convert(&mut rgba, icc.as_deref(), display);
            Ok(finish(path, "AVIF".into(), file_size, rgba, color, started))
        }
        Special::Svg => {
            let data = std::fs::read(path).map_err(DecodeError::Io)?;
            let (mut rgba, (w, h)) =
                crate::formats::decode_svg(path, &data).map_err(|e| DecodeError::Other("SVG".into(), e))?;
            let color = color::convert(&mut rgba, None, display);
            Ok(finish(
                path,
                format!("SVG ({} × {} drawing)", w.round(), h.round()),
                file_size,
                rgba,
                color,
                started,
            ))
        }
        Special::Heif => {
            use crate::heif::HeifError;
            let image = crate::heif::decode_heif(path).map_err(|e| match e {
                HeifError::CodecMissing => DecodeError::CodecMissing("HEIC"),
                HeifError::Unsupported => DecodeError::PlatformUnsupported("HEIC"),
                HeifError::Failed(e) => DecodeError::Other("HEIC".into(), e),
            })?;
            let mut rgba = image.rgba;
            check_size(rgba.width(), rgba.height())?;
            let color = color::convert(&mut rgba, image.icc.as_deref(), display);
            Ok(finish(path, "HEIC".into(), file_size, rgba, color, started))
        }
    }
}

/// The start of a PNG file, enough for the chunks before the image data.
fn png_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(1 << 20).read_to_end(&mut head).ok()?;
    Some(head)
}

fn check_size(w: u32, h: u32) -> Result<(), DecodeError> {
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(DecodeError::Image(image::ImageError::Limits(image::error::LimitError::from_kind(
            image::error::LimitErrorKind::DimensionError,
        ))));
    }
    Ok(())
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
    LoadedImage {
        path: path.to_path_buf(),
        format,
        file_size,
        pyramid,
        color,
        decode_time,
        pyramid_time,
        animated: false,
        transforms: Vec::new(),
    }
}
