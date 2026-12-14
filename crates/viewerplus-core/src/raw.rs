// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Camera RAW files (DNG, CR2/CR3, NEF, ARW, RAF, ORF, RW2, …) via `rawler`
//! (LGPL-2.1, GPL-3.0 compatible).
//!
//! For speed the full-size JPEG preview that cameras embed in the RAW file is
//! shown when it exists, as most viewers do. Otherwise the sensor data is
//! developed with rawler's default pipeline (demosaic, white balance, sRGB).

use std::path::Path;

use image::DynamicImage;
use image::metadata::Orientation;
use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::RawDevelop;
use rawler::rawsource::RawSource;

/// RAW file extensions (lower case).
pub const RAW_EXTENSIONS: &[&str] = &[
    "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "rwl", "pef", "srw",
    "3fr", "fff", "iiq", "erf", "mef", "mos", "mrw", "dcr", "kdc", "dcs", "x3f",
];

pub fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// How the picture was obtained from the RAW file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawSourceKind {
    /// The camera's embedded full-size JPEG preview.
    EmbeddedPreview,
    /// Developed from sensor data.
    Developed,
}

/// Embedded previews smaller than this (long side) are skipped in favour of
/// developing the sensor data, so that we never show a tiny thumbnail.
const MIN_PREVIEW_LONG_SIDE: u32 = 1600;

pub fn decode_raw(path: &Path) -> Result<(DynamicImage, RawSourceKind), String> {
    let source = RawSource::new(path).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;

    let orientation = decoder
        .raw_metadata(&source, &params)
        .ok()
        .and_then(|m| m.exif.orientation)
        .and_then(|o| u8::try_from(o).ok())
        .and_then(Orientation::from_exif);

    if let Ok(Some(mut preview)) = decoder.full_image(&source, &params)
        && preview.width().max(preview.height()) >= MIN_PREVIEW_LONG_SIDE
    {
        if let Some(o) = orientation {
            preview.apply_orientation(o);
        }
        return Ok((preview, RawSourceKind::EmbeddedPreview));
    }

    let raw = decoder.raw_image(&source, &params, false).map_err(|e| e.to_string())?;
    let raw_orientation = Orientation::from_exif(raw.orientation.to_u16() as u8);
    let developed = RawDevelop::default().develop_intermediate(&raw).map_err(|e| e.to_string())?;
    let mut image =
        developed.to_dynamic_image().ok_or_else(|| "cannot build the developed image".to_string())?;
    if let Some(o) = raw_orientation.or(orientation) {
        image.apply_orientation(o);
    }
    Ok((image, RawSourceKind::Developed))
}

/// A quick stand-in shown while the RAW file decodes: the camera's embedded
/// preview (or thumbnail) if its long side is at least `min_side`, rotated.
/// Unlike [`decode_raw`] this never uses the full-size image or the sensor
/// data, so it stays fast even when the file needs developing.
pub fn raw_preview(path: &Path, min_side: u32) -> Option<DynamicImage> {
    let source = RawSource::new(path).ok()?;
    let params = RawDecodeParams::default();
    let decoder = rawler::get_decoder(&source).ok()?;
    let orientation = exif_orientation(&*decoder, &source, &params);
    let mut image = [
        decoder.preview_image(&source, &params).ok().flatten(),
        decoder.thumbnail_image(&source, &params).ok().flatten(),
    ]
    .into_iter()
    .flatten()
    .max_by_key(|img| img.width().max(img.height()))
    .filter(|img| img.width().max(img.height()) >= min_side)?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Some(image)
}

fn exif_orientation(
    decoder: &dyn rawler::decoders::Decoder,
    source: &RawSource,
    params: &RawDecodeParams,
) -> Option<Orientation> {
    decoder
        .raw_metadata(source, params)
        .ok()
        .and_then(|m| m.exif.orientation)
        .and_then(|o| u8::try_from(o).ok())
        .and_then(Orientation::from_exif)
}

/// A small picture for the thumbnail strip: the camera's embedded thumbnail
/// or preview (whichever is at least `min_side` on its long side), rotated.
pub fn raw_thumbnail(path: &Path, min_side: u32) -> Option<DynamicImage> {
    let source = RawSource::new(path).ok()?;
    let params = RawDecodeParams::default();
    let decoder = rawler::get_decoder(&source).ok()?;
    let orientation = decoder
        .raw_metadata(&source, &params)
        .ok()
        .and_then(|m| m.exif.orientation)
        .and_then(|o| u8::try_from(o).ok())
        .and_then(Orientation::from_exif);
    let big_enough = |img: &DynamicImage| img.width().max(img.height()) >= min_side;
    let mut image = [
        decoder.thumbnail_image(&source, &params).ok().flatten(),
        decoder.preview_image(&source, &params).ok().flatten(),
        decoder.full_image(&source, &params).ok().flatten(),
    ]
    .into_iter()
    .flatten()
    .find(big_enough)?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_extensions() {
        assert!(is_raw(Path::new("IMG_0001.DNG")));
        assert!(is_raw(Path::new("a.cr3")));
        assert!(!is_raw(Path::new("a.jpg")));
    }

    /// Writes a small linear DNG with rawler's own writer, optionally with an
    /// embedded preview of `preview_width` pixels.
    fn write_dng(name: &str, preview_width: Option<u32>) -> (std::path::PathBuf, (usize, usize)) {
        use rawler::dng::writer::DngWriter;
        use rawler::dng::{DNG_VERSION_V1_4, DngCompression};
        use rawler::formats::tiff::{Rational, SRational};
        use rawler::tags::DngTag;

        let (w, h) = (64usize, 48usize);
        let mut data = vec![0u16; w * h * 3];
        for (i, px) in data.chunks_mut(3).enumerate() {
            let (x, y) = (i % w, i / w);
            px.copy_from_slice(&[(x * 1000) as u16, (y * 1300) as u16, 20000]);
        }
        let path = std::env::temp_dir().join(format!("viewerplus-{name}-{}.dng", std::process::id()));
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut dng = DngWriter::new(file, DNG_VERSION_V1_4).unwrap();
        dng.as_shot_neutral([Rational::new(1, 1), Rational::new(1, 1), Rational::new(1, 1)]);
        let identity = [1, 0, 0, 0, 1, 0, 0, 0, 1].map(|v| SRational::new(v, 1));
        dng.color_matrix(1, rawler::imgop::xyz::Illuminant::D65, identity);
        dng.root_ifd_mut().add_tag(DngTag::UniqueCameraModel, "ViewerPlus Test");
        let mut frame = dng.subframe_on_root(0);
        frame.rgb_image_u16(&data, w, h, DngCompression::Uncompressed, 1).unwrap();
        frame.finalize().unwrap();
        if let Some(pw) = preview_width {
            let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                pw,
                pw * 3 / 4,
                image::Rgb([90, 140, 200]),
            ));
            let mut frame = dng.subframe(1);
            frame.preview(&img, 0.8).unwrap();
            frame.finalize().unwrap();
        }
        dng.close().unwrap();
        (path, (w, h))
    }

    #[test]
    fn opens_generated_dng() {
        let (path, (w, h)) = write_dng("open", None);
        let result = decode_raw(&path);
        let preview = raw_preview(&path, 1);
        let _ = std::fs::remove_file(&path);
        let (image, kind) = result.expect("generated DNG should decode");
        assert_eq!((image.width(), image.height()), (w as u32, h as u32));
        assert_eq!(kind, RawSourceKind::Developed);
        assert!(preview.is_none(), "no embedded preview was written");
    }

    #[test]
    fn embedded_preview_is_offered_before_developing() {
        let (path, _) = write_dng("preview", Some(1024));
        let preview = raw_preview(&path, 640);
        let too_small = raw_preview(&path, 2000);
        let full = decode_raw(&path);
        let _ = std::fs::remove_file(&path);
        let preview = preview.expect("1024 px preview should be used");
        assert_eq!((preview.width(), preview.height()), (1024, 768));
        assert!(too_small.is_none());
        // Smaller than MIN_PREVIEW_LONG_SIDE, so the full decode still develops.
        assert_eq!(full.expect("decode").1, RawSourceKind::Developed);
    }
}
