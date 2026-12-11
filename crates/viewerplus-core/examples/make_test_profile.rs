// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Writes a Display P3-like ICC profile, for testing colour management
//! without a wide-gamut monitor:
//!
//! cargo run -p viewerplus-core --example make_test_profile -- test-p3.icc
//! VIEWERPLUS_DISPLAY_ICC=test-p3.icc cargo run -p viewerplus-app -- photo.jpg

use lcms2::{CIExyY, CIExyYTRIPLE, Profile, ToneCurve};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "test-p3.icc".into());
    let white = CIExyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let primaries = CIExyYTRIPLE {
        Red: CIExyY { x: 0.680, y: 0.320, Y: 1.0 },
        Green: CIExyY { x: 0.265, y: 0.690, Y: 1.0 },
        Blue: CIExyY { x: 0.150, y: 0.060, Y: 1.0 },
    };
    let curve = ToneCurve::new(2.2);
    let profile = Profile::new_rgb(&white, &primaries, &[&curve, &curve, &curve]).expect("profile");
    std::fs::write(&out, profile.icc().expect("encode icc")).expect("write icc");
    println!("wrote {out}");
}
