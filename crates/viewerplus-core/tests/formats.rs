// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Sample files in every built-in format, compared with a reference PNG
//! (NFR-COMP-02). The samples were made with ffmpeg (libaom, libjxl,
//! libwebp) and Pillow from `reference.png`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use viewerplus_core::anim::Player;
use viewerplus_core::load_image;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

/// Mean absolute difference per channel (0-255) between the decoded file and
/// the reference, over the colour channels of opaque pixels.
fn mean_diff(sample: &str, reference: &str) -> f64 {
    let img = load_image(&data(sample), None).unwrap_or_else(|e| panic!("{sample}: {e}"));
    let reference = image::open(data(reference)).unwrap().into_rgba8();
    assert_eq!((img.width(), img.height()), reference.dimensions(), "{sample} size");
    let decoded = img.pyramid.copy_rect(0, 0, 0, img.width(), img.height());
    let mut total = 0u64;
    let mut n = 0u64;
    for (a, b) in decoded.as_chunks::<4>().0.iter().zip(reference.pixels()) {
        if b[3] == 255 {
            for c in 0..3 {
                total += (a[c] as i32 - b[c] as i32).unsigned_abs() as u64;
                n += 1;
            }
        }
    }
    total as f64 / n as f64
}

#[test]
fn lossy_and_lossless_formats_match_reference() {
    for (file, limit) in [
        ("sample.webp", 0.01),
        ("sample.jpg", 6.0),
        ("sample-8bit.avif", 4.0),
        ("sample-10bit.avif", 4.0),
        ("sample.jxl", 0.5),
    ] {
        let d = mean_diff(file, "reference.png");
        assert!(d <= limit, "{file}: mean difference {d:.2} > {limit}");
    }
}

#[test]
fn avif_alpha() {
    let img = load_image(&data("sample-alpha.avif"), None).unwrap();
    let px = img.pyramid.copy_rect(0, 0, 0, img.width(), img.height());
    assert_eq!(px[3], 0, "top rows are transparent");
    let last = px.len() - 1;
    assert_eq!(px[last], 255, "bottom rows are opaque");
    assert!(mean_diff("sample-alpha.avif", "reference-alpha.png") <= 4.0);
}

#[test]
fn format_names() {
    for (file, name) in [("sample.jxl", "JPEG XL"), ("sample-8bit.avif", "AVIF"), ("sample.webp", "WEBP")] {
        assert_eq!(load_image(&data(file), None).unwrap().format, name);
    }
}

#[test]
fn svg_is_rendered_sharp() {
    let img = load_image(&data("sample.svg"), None).unwrap();
    // A 96 × 64 drawing is rendered at 2048 px on the long side.
    assert_eq!((img.width(), img.height()), (2048, 1365));
    let row = img.pyramid.copy_rect(0, 0, 600, img.width(), 1);
    assert_eq!(&row[..4], &[255, 0, 0, 255]);
    assert_eq!(&row[row.len() - 4..], &[0, 0, 255, 255]);
}

#[test]
fn animations_are_detected_and_play() {
    for file in ["anim.gif", "anim.png", "anim.webp"] {
        let img = load_image(&data(file), None).unwrap();
        assert!(img.animated, "{file} should be animated");
        let mut player = Player::start(&data(file), None, vec![], 1 << 30);
        let started = Instant::now();
        let mut seen = Vec::new();
        while seen.len() < 6 {
            match player.advance() {
                Some(f) => seen.push(f.index),
                None => {
                    assert!(player.error().is_none(), "{file}: {:?}", player.error());
                    assert!(started.elapsed() < Duration::from_secs(10), "{file} timed out");
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
        assert_eq!(seen, [0, 1, 2, 3, 0, 1], "{file}");
        assert_eq!(player.frame_count(), Some(4), "{file}");
    }
    for file in ["reference.png", "sample.webp"] {
        assert!(!load_image(&data(file), None).unwrap().animated, "{file} is a still image");
    }
}

#[test]
fn heic_without_codec_reports_it() {
    // A HEIF header with no image data: on Linux this is "not supported
    // yet", on Windows/macOS the OS codec rejects it. It must never panic.
    let dir = std::env::temp_dir().join(format!("vp-heic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("empty.heic");
    let mut bytes = 24u32.to_be_bytes().to_vec();
    bytes.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
    std::fs::write(&path, bytes).unwrap();
    assert!(load_image(&path, None).is_err());
    std::fs::remove_dir_all(&dir).ok();
}
