// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Thumbnails for the strip below the image (FR-THUMB-01).
//!
//! Thumbnails are made the cheapest way the format allows (JPEG decodes at
//! 1/8 size, RAW files use the camera's embedded thumbnail) and kept in a disk
//! cache keyed by path, size and modification time, so a folder opens
//! instantly the second time. The cache has a size cap and drops the least
//! recently used files.

use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage, RgbaImage};

use crate::color;

/// Long side of a stored thumbnail, enough for a sharp 64 px cell at 200 %.
pub const THUMB_SIZE: u32 = 128;
/// Default disk cache cap.
pub const DEFAULT_CACHE_BYTES: u64 = 512 * 1024 * 1024;

/// Makes a thumbnail for `path`, at most [`THUMB_SIZE`] on its long side, in sRGB.
pub fn make_thumbnail(path: &Path) -> Result<RgbaImage, String> {
    let image = if crate::raw::is_raw(path) {
        crate::raw::raw_thumbnail(path, THUMB_SIZE).map(DynamicImage::into_rgba8)
    } else {
        jpeg_thumbnail(path)
    };
    let image = match image {
        Some(i) => i,
        None => {
            // Everything else: decode fully and use the smallest pyramid level
            // that is still large enough.
            let loaded = crate::decode::load_image(path, None).map_err(|e| e.to_string())?;
            let p = &loaded.pyramid;
            let level = (0..p.level_count())
                .rev()
                .find(|&i| p.level(i).width().max(p.level(i).height()) >= THUMB_SIZE)
                .unwrap_or(0);
            p.level(level).clone()
        }
    };
    Ok(fit(image))
}

fn fit(image: RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    if w.max(h) <= THUMB_SIZE {
        return image;
    }
    let scale = THUMB_SIZE as f32 / w.max(h) as f32;
    let (tw, th) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    image::imageops::resize(&image, tw, th, FilterType::Triangle)
}

/// JPEG decoded at 1/2 to 1/8 scale straight from the DCT coefficients.
fn jpeg_thumbnail(path: &Path) -> Option<RgbaImage> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(file));
    decoder.read_info().ok()?;
    let target = THUMB_SIZE as u16;
    let (w, h) = decoder.scale(target, target).ok()?;
    let pixels = decoder.decode().ok()?;
    let image = match decoder.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            DynamicImage::ImageRgb8(RgbImage::from_raw(w as u32, h as u32, pixels)?)
        }
        jpeg_decoder::PixelFormat::L8 => {
            DynamicImage::ImageLuma8(image::GrayImage::from_raw(w as u32, h as u32, pixels)?)
        }
        // CMYK and 16-bit JPEGs take the general path.
        _ => return None,
    };
    let mut image = image;
    let mut header = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let icc = header.icc_profile().ok().flatten();
    if let Ok(o) = header.orientation() {
        image.apply_orientation(o);
    }
    let mut rgba = image.into_rgba8();
    color::convert(&mut rgba, icc.as_deref(), None);
    Some(rgba)
}

/// Thumbnails stored on disk.
pub struct ThumbCache {
    dir: PathBuf,
    max_bytes: u64,
}

impl ThumbCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        ThumbCache { dir, max_bytes }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Cached thumbnail, if the file has not changed since it was made.
    pub fn get(&self, path: &Path) -> Option<RgbaImage> {
        let key = cache_key(path)?;
        for ext in ["jpg", "png"] {
            let file = self.dir.join(format!("{key}.{ext}"));
            if let Ok(img) = image::open(&file) {
                // Touch, so pruning keeps recently used thumbnails.
                let _ = fs::File::options()
                    .append(true)
                    .open(&file)
                    .and_then(|f| f.set_modified(SystemTime::now()));
                return Some(img.into_rgba8());
            }
        }
        None
    }

    /// Stores `thumb` for `path`. Opaque thumbnails are JPEG (small), ones
    /// with transparency PNG.
    pub fn put(&self, path: &Path, thumb: &RgbaImage) {
        let Some(key) = cache_key(path) else { return };
        if fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let opaque = thumb.pixels().all(|p| p[3] == 255);
        let (ext, result) = if opaque {
            let rgb = DynamicImage::ImageRgba8(thumb.clone()).into_rgb8();
            let file = self.dir.join(format!("{key}.jpg.tmp"));
            let r = fs::File::create(&file).map_err(|e| e.to_string()).and_then(|f| {
                let mut enc =
                    image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 85);
                enc.encode_image(&rgb).map_err(|e| e.to_string())
            });
            ("jpg", r)
        } else {
            let file = self.dir.join(format!("{key}.png.tmp"));
            ("png", thumb.save_with_format(&file, image::ImageFormat::Png).map_err(|e| e.to_string()))
        };
        let tmp = self.dir.join(format!("{key}.{ext}.tmp"));
        if result.is_ok() {
            let _ = fs::rename(&tmp, self.dir.join(format!("{key}.{ext}")));
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }

    /// Deletes the least recently used thumbnails until the cache is below
    /// 80 % of its cap. Returns the number of files removed.
    pub fn prune(&self) -> usize {
        let Ok(entries) = fs::read_dir(&self.dir) else { return 0 };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file().then(|| (m.modified().unwrap_or(UNIX_EPOCH), m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= self.max_bytes {
            return 0;
        }
        files.sort_by_key(|f| f.0);
        let goal = self.max_bytes / 10 * 8;
        let mut removed = 0;
        for (_, len, path) in files {
            if total <= goal {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total -= len;
                removed += 1;
            }
        }
        removed
    }
}

/// Stable key from the absolute path, file size and modification time
/// (FNV-1a, so it does not change between Rust versions).
fn cache_key(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(abs.to_string_lossy().as_bytes());
    feed(&meta.len().to_le_bytes());
    feed(&mtime.to_le_bytes());
    feed(&THUMB_SIZE.to_le_bytes());
    Some(format!("{h:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vp-thumb-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn jpeg_thumbnail_is_small_and_keeps_aspect() {
        let dir = temp_dir("jpeg");
        let path = dir.join("big.jpg");
        RgbImage::from_pixel(2000, 1000, image::Rgb([10, 200, 30])).save(&path).unwrap();
        let t = make_thumbnail(&path).unwrap();
        assert_eq!(t.dimensions(), (128, 64));
        let p = t.get_pixel(60, 30);
        assert!(p[1] > 180 && p[0] < 40, "{p:?}");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn png_with_alpha_round_trips_through_cache() {
        let dir = temp_dir("cache");
        let path = dir.join("a.png");
        RgbaImage::from_pixel(300, 300, image::Rgba([255, 0, 0, 100])).save(&path).unwrap();
        let cache = ThumbCache::new(dir.join("cache"), 1 << 20);
        assert!(cache.get(&path).is_none());
        let t = make_thumbnail(&path).unwrap();
        assert_eq!(t.dimensions(), (128, 128));
        cache.put(&path, &t);
        let back = cache.get(&path).expect("cached");
        assert_eq!(back.get_pixel(5, 5)[3], 100);
        // Changing the file invalidates the entry.
        std::thread::sleep(std::time::Duration::from_millis(20));
        RgbaImage::from_pixel(301, 300, image::Rgba([0, 0, 255, 255])).save(&path).unwrap();
        assert!(cache.get(&path).is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn prune_drops_oldest() {
        let dir = temp_dir("prune");
        let cache = ThumbCache::new(dir.clone(), 1000);
        for i in 0..5 {
            fs::write(dir.join(format!("{i}.jpg")), vec![0u8; 400]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        assert_eq!(cache.prune(), 3);
        assert!(dir.join("4.jpg").exists() && dir.join("3.jpg").exists());
        assert!(!dir.join("0.jpg").exists());
        fs::remove_dir_all(&dir).ok();
    }
}
