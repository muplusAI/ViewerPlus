// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Writes a synthetic test image for the spike benchmarks.
//!
//! cargo run --release -p viewerplus-core --example make_test_image -- 4000 3000 test-12mp.jpg
//! cargo run --release -p viewerplus-core --example make_test_image -- 10000 10000 test-100mp.jpg

use image::{Rgb, RgbImage};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("usage: make_test_image <width> <height> <output.jpg|png|...>");
        std::process::exit(2);
    }
    let w: u32 = args[1].parse().expect("width");
    let h: u32 = args[2].parse().expect("height");
    let img = RgbImage::from_fn(w, h, |x, y| {
        // Smooth gradients plus a fine grid so that scaling artefacts show up.
        let grid = x % 100 == 0 || y % 100 == 0;
        let fine = (x / 4 + y / 4) % 2 == 0 && (x / 500 + y / 500) % 2 == 0;
        if grid {
            Rgb([255, 255, 255])
        } else if fine {
            Rgb([30, 30, 30])
        } else {
            Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x + y) % 256) as u8])
        }
    });
    img.save(&args[3]).expect("save image");
    println!("wrote {} ({w}x{h})", args[3]);
}
