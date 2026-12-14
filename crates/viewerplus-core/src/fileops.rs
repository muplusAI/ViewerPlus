// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! File operations (M5): saving a rotation, copying and moving files.
//!
//! JPEG rotation is lossless: only the EXIF orientation tag changes, the
//! picture data is copied byte for byte (FR-EDIT-02). Lossless formats (PNG,
//! BMP, TIFF, …) are decoded, turned and encoded again, which loses nothing.
//! Lossy formats other than JPEG are refused rather than recompressed.

use std::path::{Path, PathBuf};

use crate::pyramid::Transform;
use crate::strip::safe_replace;

/// A 2×2 matrix acting on pixel offsets (x right, y down). Every rotation
/// and flip of a picture is one of the eight such matrices with entries in
/// {-1, 0, 1}, and so is every EXIF orientation.
type M = [[i8; 2]; 2];

fn matrix(op: Transform) -> M {
    match op {
        Transform::RotateRight => [[0, -1], [1, 0]],
        Transform::RotateLeft => [[0, 1], [-1, 0]],
        Transform::FlipHorizontal => [[-1, 0], [0, 1]],
        Transform::FlipVertical => [[1, 0], [0, -1]],
    }
}

/// EXIF orientation as the transform from stored pixels to the upright picture.
fn orientation_matrix(o: u16) -> M {
    match o {
        2 => [[-1, 0], [0, 1]],
        3 => [[-1, 0], [0, -1]],
        4 => [[1, 0], [0, -1]],
        5 => [[0, 1], [1, 0]],
        6 => [[0, -1], [1, 0]],
        7 => [[0, -1], [-1, 0]],
        8 => [[0, 1], [-1, 0]],
        _ => [[1, 0], [0, 1]],
    }
}

fn orientation_of(m: M) -> u16 {
    (1..=8).find(|&o| orientation_matrix(o) == m).unwrap_or(1)
}

fn mul(a: M, b: M) -> M {
    let mut r = [[0i8; 2]; 2];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = a[i][0] * b[0][j] + a[i][1] * b[1][j];
        }
    }
    r
}

/// The EXIF orientation after applying `ops` (in order) on top of `current`.
pub fn compose_orientation(current: u16, ops: &[Transform]) -> u16 {
    let m = ops.iter().fold(orientation_matrix(current), |acc, &op| mul(matrix(op), acc));
    orientation_of(m)
}

/// Whether `ops` together change nothing (e.g. four right turns).
pub fn is_identity(ops: &[Transform]) -> bool {
    compose_orientation(1, ops) == 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotateSave {
    /// JPEG: only the orientation tag changed.
    JpegLossless,
    /// Decoded and saved again without loss.
    Reencoded,
}

/// Saves the view rotation/flip `ops` into the file at `path`, replacing it safely.
pub fn save_rotation(path: &Path, ops: &[Transform]) -> Result<RotateSave, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let out = set_jpeg_orientation(&data, ops)?;
        safe_replace(path, &out)?;
        return Ok(RotateSave::JpegLossless);
    }
    let format = match ext.as_str() {
        "png" => image::ImageFormat::Png,
        "bmp" => image::ImageFormat::Bmp,
        "tif" | "tiff" => image::ImageFormat::Tiff,
        "tga" => image::ImageFormat::Tga,
        "qoi" => image::ImageFormat::Qoi,
        _ => return Err(format!("unsupported:{}", ext.to_uppercase())),
    };
    if crate::anim::might_animate(format) && crate::anim::is_animated(path) {
        return Err("animated".into());
    }
    let reader = image::ImageReader::open(path).map_err(|e| e.to_string())?;
    let mut decoder =
        reader.with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(|e| e.to_string())?;
    use image::ImageDecoder;
    let icc = decoder.icc_profile().ok().flatten();
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    for &op in ops {
        img = match op {
            Transform::RotateLeft => img.rotate270(),
            Transform::RotateRight => img.rotate90(),
            Transform::FlipHorizontal => img.fliph(),
            Transform::FlipVertical => img.flipv(),
        };
    }
    let mut out = Vec::new();
    {
        let mut cursor = std::io::Cursor::new(&mut out);
        if format == image::ImageFormat::Png {
            use image::ImageEncoder;
            let mut enc = image::codecs::png::PngEncoder::new(&mut cursor);
            if let Some(icc) = icc {
                let _ = enc.set_icc_profile(icc);
            }
            enc.write_image(img.as_bytes(), img.width(), img.height(), img.color().into())
                .map_err(|e| e.to_string())?;
        } else {
            img.write_to(&mut cursor, format).map_err(|e| e.to_string())?;
        }
    }
    safe_replace(path, &out)?;
    Ok(RotateSave::Reencoded)
}

/// Returns the JPEG with its EXIF orientation updated for `ops`. Adds a
/// small EXIF block when the file has none. Picture data is not touched.
pub fn set_jpeg_orientation(data: &[u8], ops: &[Transform]) -> Result<Vec<u8>, String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG file".into());
    }
    let mut at = 2;
    let mut insert_at = 2;
    loop {
        if at + 4 > data.len() || data[at] != 0xFF {
            return Err("damaged JPEG structure".into());
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if marker == 0xDA {
            break;
        }
        let len = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        let end = at + 2 + len;
        if len < 2 || end > data.len() {
            return Err("damaged JPEG segment".into());
        }
        let body = &data[at + 4..end];
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            let tiff_start = at + 10;
            let mut out = data.to_vec();
            if let Some(entry) = orientation_entry(&data[tiff_start..end]) {
                let (value_at, le) = entry;
                let pos = tiff_start + value_at;
                let b = [out[pos], out[pos + 1]];
                let current = if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) };
                let new = compose_orientation(current, ops);
                let bytes = if le { new.to_le_bytes() } else { new.to_be_bytes() };
                out[pos..pos + 2].copy_from_slice(&bytes);
                return Ok(out);
            }
            // EXIF without an orientation tag: add our own block in front of it.
            insert_at = at;
            break;
        }
        // Keep JFIF (APP0) first.
        if marker == 0xE0 {
            insert_at = end;
        }
        at = end;
    }
    let new = compose_orientation(1, ops);
    let mut out = Vec::with_capacity(data.len() + 40);
    out.extend_from_slice(&data[..insert_at]);
    out.extend_from_slice(&crate::strip::orientation_app1(new));
    out.extend_from_slice(&data[insert_at..]);
    Ok(out)
}

/// Finds the orientation entry in IFD0: (offset of its value in the TIFF block, little-endian).
fn orientation_entry(tiff: &[u8]) -> Option<(usize, bool)> {
    let le = match tiff.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b = tiff.get(at..at + 2)?;
        Some(if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    };
    let b = tiff.get(4..8)?;
    let ifd = if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    } as usize;
    let count = u16_at(ifd)? as usize;
    (0..count).map(|i| ifd + 2 + i * 12).find(|&e| u16_at(e) == Some(0x0112)).and_then(|e| {
        // Type SHORT, one value, stored inline.
        (u16_at(e + 2) == Some(3) && tiff.len() >= e + 10).then_some((e + 8, le))
    })
}

/// A free name in `dir` for `name`: "photo.jpg", then "photo (2).jpg", ….
pub fn unique_destination(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("some number is free")
}

/// Copies `path` into `dir`; never overwrites. Returns the new path.
pub fn copy_to(path: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("no file name"))?;
    let dest = unique_destination(dir, name);
    std::fs::copy(path, &dest)?;
    Ok(dest)
}

/// Moves `path` into `dir`; never overwrites. Works across drives.
pub fn move_to(path: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("no file name"))?;
    let dest = unique_destination(dir, name);
    if std::fs::rename(path, &dest).is_err() {
        std::fs::copy(path, &dest)?;
        if let Err(e) = std::fs::remove_file(path) {
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transform::*;

    #[test]
    fn orientation_algebra() {
        assert_eq!(compose_orientation(1, &[RotateRight]), 6);
        assert_eq!(compose_orientation(1, &[RotateLeft]), 8);
        assert_eq!(compose_orientation(6, &[RotateRight]), 3);
        assert_eq!(compose_orientation(6, &[RotateLeft]), 1);
        assert_eq!(compose_orientation(1, &[FlipHorizontal]), 2);
        assert_eq!(compose_orientation(1, &[RotateRight, FlipHorizontal]), 5);
        assert!(is_identity(&[RotateRight; 4]));
        assert!(is_identity(&[FlipVertical, FlipVertical]));
        // Every orientation and every operation stays inside the eight.
        for o in 1..=8 {
            for op in [RotateLeft, RotateRight, FlipHorizontal, FlipVertical] {
                let n = compose_orientation(o, &[op]);
                assert!((1..=8).contains(&n));
            }
        }
    }

    fn plain_jpeg() -> Vec<u8> {
        let mut jpeg = Vec::new();
        image::RgbImage::new(16, 8)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .unwrap();
        jpeg
    }

    fn read_orientation(jpeg: &[u8]) -> Option<u16> {
        let at = jpeg.windows(6).position(|w| w == b"Exif\0\0")? + 6;
        let (pos, le) = orientation_entry(&jpeg[at..])?;
        let b = [jpeg[at + pos], jpeg[at + pos + 1]];
        Some(if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    #[test]
    fn jpeg_orientation_tag() {
        let plain = plain_jpeg();
        let mut tagged = plain[..2].to_vec();
        tagged.extend(crate::strip::orientation_app1(6));
        tagged.extend_from_slice(&plain[2..]);
        assert_eq!(read_orientation(&tagged), Some(6));
        for ops in [vec![RotateRight], vec![RotateLeft, FlipHorizontal], vec![FlipVertical]] {
            let out = set_jpeg_orientation(&tagged, &ops).unwrap();
            assert_eq!(out.len(), tagged.len(), "tag changed in place");
            assert_eq!(read_orientation(&out), Some(compose_orientation(6, &ops)));
        }
        // The new tag shows exactly what the view showed.
        let base = image::load_from_memory(&plain).unwrap();
        let apply = |img: &image::DynamicImage, o: u16| {
            let mut img = img.clone();
            img.apply_orientation(image::metadata::Orientation::from_exif(o as u8).unwrap());
            img
        };
        for ops in [vec![RotateRight], vec![RotateRight, FlipHorizontal], vec![FlipVertical, RotateLeft]] {
            let mut view = apply(&base, 6);
            for op in &ops {
                view = match op {
                    RotateLeft => view.rotate270(),
                    RotateRight => view.rotate90(),
                    FlipHorizontal => view.fliph(),
                    FlipVertical => view.flipv(),
                };
            }
            assert_eq!(apply(&base, compose_orientation(6, &ops)).to_rgb8(), view.to_rgb8(), "{ops:?}");
        }
        // Without EXIF, a block is added and the file still decodes the same.
        let out = set_jpeg_orientation(&plain, &[RotateRight]).unwrap();
        assert_eq!(read_orientation(&out), Some(6));
        assert_eq!(
            image::load_from_memory(&out).unwrap().to_rgb8(),
            image::load_from_memory(&plain).unwrap().to_rgb8()
        );
    }

    #[test]
    fn png_rotation_and_unique_names() {
        let dir = std::env::temp_dir().join(format!("vp-fileops-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        let img = image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8 * 50, y as u8 * 50, 0, 255]));
        img.save(&path).unwrap();
        assert_eq!(save_rotation(&path, &[RotateRight]).unwrap(), RotateSave::Reencoded);
        let turned = image::open(&path).unwrap().to_rgba8();
        assert_eq!(turned.dimensions(), (2, 3));
        assert_eq!(turned, image::imageops::rotate90(&img));
        assert!(save_rotation(&dir.join("x.webp"), &[RotateRight]).unwrap_err().starts_with("unsupported"));

        let other = dir.join("sub");
        std::fs::create_dir_all(&other).unwrap();
        let c1 = copy_to(&path, &other).unwrap();
        let c2 = copy_to(&path, &other).unwrap();
        assert_eq!(c1.file_name().unwrap(), "a.png");
        assert_eq!(c2.file_name().unwrap(), "a (2).png");
        let moved = move_to(&c2, &dir).unwrap();
        assert_eq!(moved.file_name().unwrap(), "a (2).png");
        assert!(!c2.exists() && moved.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
