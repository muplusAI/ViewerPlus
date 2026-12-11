// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Draws the "V+" app icon and writes PNG sizes plus a Windows .ico.
//!
//! cargo run --release -p viewerplus-core --example make_icon -- assets/icon

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, Rgba, RgbaImage};

const ACCENT: [f32; 3] = [240.0, 164.0, 58.0]; // #f0a43a
const INK: [f32; 3] = [42.0, 26.0, 0.0]; // #2a1a00

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "assets/icon".into());
    let out = Path::new(&out);
    std::fs::create_dir_all(out).expect("create output folder");
    let sizes = [16u32, 24, 32, 48, 64, 128, 256];
    let images: Vec<RgbaImage> = sizes.iter().map(|&s| draw(s)).collect();
    for (img, size) in images.iter().zip(sizes) {
        img.save(out.join(format!("viewerplus-{size}.png"))).expect("save png");
    }
    let frames: Vec<IcoFrame<'_>> = images
        .iter()
        .map(|img| {
            IcoFrame::as_png(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8)
                .expect("encode frame")
        })
        .collect();
    let file = BufWriter::new(File::create(out.join("viewerplus.ico")).expect("create ico"));
    IcoEncoder::new(file).encode_images(&frames).expect("write ico");
    println!("wrote icons to {}", out.display());
}

/// Coverage-based drawing with 8x8 supersampling. Coordinates are 0..1.
fn draw(size: u32) -> RgbaImage {
    const SS: u32 = 8;
    let mut img = RgbaImage::new(size, size);
    for py in 0..size {
        for px in 0..size {
            let (mut bg, mut ink) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    if in_rounded_square(x, y) {
                        bg += 1;
                        if in_glyph(x, y) {
                            ink += 1;
                        }
                    }
                }
            }
            let n = (SS * SS) as f32;
            let alpha = bg as f32 / n;
            if alpha == 0.0 {
                continue;
            }
            let t = ink as f32 / bg as f32;
            let c = |i: usize| (ACCENT[i] * (1.0 - t) + INK[i] * t).round() as u8;
            img.put_pixel(px, py, Rgba([c(0), c(1), c(2), (alpha * 255.0).round() as u8]));
        }
    }
    img
}

fn in_rounded_square(x: f32, y: f32) -> bool {
    let (m, r) = (0.04, 0.22);
    let qx = (x - 0.5).abs() - (0.5 - m - r);
    let qy = (y - 0.5).abs() - (0.5 - m - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) <= r
}

fn in_glyph(x: f32, y: f32) -> bool {
    // "V": two thick strokes meeting at the bottom.
    let v = seg_dist(x, y, (0.17, 0.27), (0.38, 0.74)) <= 0.065
        || seg_dist(x, y, (0.38, 0.74), (0.59, 0.27)) <= 0.065;
    // "+": upper right.
    let (cx, cy, arm, half) = (0.755, 0.40, 0.13, 0.05);
    let plus = ((x - cx).abs() <= arm && (y - cy).abs() <= half)
        || ((x - cx).abs() <= half && (y - cy).abs() <= arm);
    v || plus
}

fn seg_dist(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (px, py) = (a.0 + t * dx - x, a.1 + t * dy - y);
    (px * px + py * py).sqrt()
}
