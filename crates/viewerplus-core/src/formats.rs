// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Recognising formats that the `image` crate does not decode itself, and
//! decoders for AVIF and SVG.
//!
//! JPEG XL goes through the `image` crate via jxl-oxide's decoding hook
//! (see [`register_hooks`]); HEIC goes to the operating system (see
//! [`crate::heif`]).

use std::io::Read;
use std::path::Path;
use std::sync::{LazyLock, Once};

use image::RgbaImage;

/// Formats with their own decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Special {
    Avif,
    Heif,
    Svg,
}

/// Looks at the first bytes (and, for SVG, the extension) of `path`.
pub fn sniff(path: &Path) -> Option<Special> {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("svg" | "svgz")) {
        return Some(Special::Svg);
    }
    let mut head = [0u8; 32];
    let n = std::fs::File::open(path).and_then(|mut f| read_up_to(&mut f, &mut head)).ok()?;
    sniff_bytes(&head[..n])
}

fn read_up_to(f: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match f.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// ISO-BMFF `ftyp` brands: AVIF (AV1) or HEIF (HEVC and friends).
pub fn sniff_bytes(head: &[u8]) -> Option<Special> {
    if head.len() < 12 || &head[4..8] != b"ftyp" {
        return None;
    }
    let box_len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let end = box_len.clamp(12, head.len());
    // Major brand at 8..12, then minor version, then compatible brands.
    let mut brands = vec![&head[8..12]];
    let mut at = 16;
    while at + 4 <= end {
        brands.push(&head[at..at + 4]);
        at += 4;
    }
    let has = |b: &[u8]| brands.contains(&b);
    if has(b"avif") || has(b"avis") {
        Some(Special::Avif)
    } else if ["heic", "heix", "heim", "heis", "hevc", "hevx", "mif1", "msf1"]
        .iter()
        .any(|b| has(b.as_bytes()))
    {
        Some(Special::Heif)
    } else {
        None
    }
}

/// Lets the `image` crate open JPEG XL. Safe to call more than once.
pub fn register_hooks() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        jxl_oxide::integration::register_image_decoding_hook();
    });
}

/// Decodes an AVIF still image to 8-bit RGBA.
pub fn decode_avif(data: &[u8]) -> Result<RgbaImage, String> {
    use avif_decode::Image;
    let image =
        avif_decode::Decoder::from_avif(data).and_then(|d| d.to_image()).map_err(|e| e.to_string())?;
    let (w, h, pixels): (usize, usize, Vec<u8>) = match image {
        Image::Rgb8(img) => {
            (img.width(), img.height(), img.pixels().flat_map(|p| [p.r, p.g, p.b, 255]).collect())
        }
        Image::Rgba8(img) => {
            (img.width(), img.height(), img.pixels().flat_map(|p| [p.r, p.g, p.b, p.a]).collect())
        }
        Image::Gray8(img) => (
            img.width(),
            img.height(),
            img.pixels().flat_map(|p| [p.value(), p.value(), p.value(), 255]).collect(),
        ),
        Image::Rgb16(img) => (
            img.width(),
            img.height(),
            img.pixels().flat_map(|p| [to8(p.r), to8(p.g), to8(p.b), 255]).collect(),
        ),
        Image::Rgba16(img) => (
            img.width(),
            img.height(),
            img.pixels().flat_map(|p| [to8(p.r), to8(p.g), to8(p.b), to8(p.a)]).collect(),
        ),
        Image::Gray16(img) => (
            img.width(),
            img.height(),
            img.pixels().flat_map(|p| [to8(p.value()), to8(p.value()), to8(p.value()), 255]).collect(),
        ),
    };
    RgbaImage::from_raw(w as u32, h as u32, pixels).ok_or_else(|| "AVIF size mismatch".to_string())
}

/// avif-decode scales high bit depth output to the full 16-bit range.
fn to8(v: u16) -> u8 {
    ((v as u32 * 255 + 32_767) / 65_535) as u8
}

/// SVGs have no pixel size of their own; render small drawings larger so
/// they look sharp, and cap huge ones.
const SVG_MIN_LONG_SIDE: f32 = 2048.0;
const SVG_MAX_LONG_SIDE: f32 = 8192.0;

static FONTS: LazyLock<resvg::usvg::FontdbResolver> = LazyLock::new(resvg::usvg::FontdbResolver::system);

/// Renders an SVG (or gzip-compressed SVGZ) file. Returns the image and the
/// drawing's own size.
pub fn decode_svg(path: &Path, data: &[u8]) -> Result<(RgbaImage, (f32, f32)), String> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options {
        resources_dir: std::fs::canonicalize(path).ok().and_then(|p| p.parent().map(Path::to_path_buf)),
        ..usvg::Options::default()
    };
    let resolvers = usvg::Resolvers { font: &*FONTS, ..usvg::Resolvers::default() };
    let tree = usvg::Tree::from_data(data, &options, &resolvers).map_err(|e| e.to_string())?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    let long = w.max(h).max(1.0);
    let scale = if long < SVG_MIN_LONG_SIDE {
        SVG_MIN_LONG_SIDE / long
    } else if long > SVG_MAX_LONG_SIDE {
        SVG_MAX_LONG_SIDE / long
    } else {
        1.0
    };
    let pw = ((w * scale).round() as u32).max(1);
    let ph = ((h * scale).round() as u32).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph).ok_or("SVG too large")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let rgba = RgbaImage::from_raw(pw, ph, pixmap.take_demultiplied()).ok_or("SVG size mismatch")?;
    Ok((rgba, (w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ftyp(major: &[u8; 4], compat: &[&[u8; 4]]) -> Vec<u8> {
        let len = 16 + 4 * compat.len();
        let mut v = (len as u32).to_be_bytes().to_vec();
        v.extend_from_slice(b"ftyp");
        v.extend_from_slice(major);
        v.extend_from_slice(&[0, 0, 0, 0]);
        for c in compat {
            v.extend_from_slice(*c);
        }
        v
    }

    #[test]
    fn brands() {
        assert_eq!(sniff_bytes(&ftyp(b"avif", &[b"mif1"])), Some(Special::Avif));
        assert_eq!(sniff_bytes(&ftyp(b"mif1", &[b"avif"])), Some(Special::Avif));
        assert_eq!(sniff_bytes(&ftyp(b"heic", &[b"mif1"])), Some(Special::Heif));
        assert_eq!(sniff_bytes(&ftyp(b"mif1", &[b"heic"])), Some(Special::Heif));
        assert_eq!(sniff_bytes(&ftyp(b"isom", &[b"mp41"])), None);
        assert_eq!(sniff_bytes(b"\x89PNG\r\n\x1a\n...."), None);
    }

    #[test]
    fn eight_bit_from_sixteen() {
        assert_eq!(to8(0), 0);
        assert_eq!(to8(65_535), 255);
        assert_eq!(to8(32_896), 128);
    }
}
