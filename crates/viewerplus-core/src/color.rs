// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Colour management with Little CMS (`lcms2`, MIT).
//!
//! Spike scope: images with an embedded ICC profile (Display P3, Adobe RGB,
//! ProPhoto, …) are converted to sRGB, which is what most monitors and the
//! UI toolkit assume. Converting to the *actual monitor profile* (needed for
//! wide-gamut displays such as MacBook P3 panels) is the next step and is
//! tracked in docs/spike.md, criterion 4.

use image::RgbaImage;
use lcms2::{ColorSpaceSignature, Flags, InfoType, Intent, Locale, PixelFormat, Profile, Transform};

/// Result of colour-managing one image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorInfo {
    /// No embedded profile: assumed sRGB, shown as is.
    AssumedSrgb,
    /// The embedded profile is sRGB, nothing to convert.
    EmbeddedSrgb,
    /// Converted from the named embedded profile to sRGB.
    Converted(String),
    /// A profile was present but unusable (corrupt, or not RGB); shown as is.
    Ignored(String),
}

impl ColorInfo {
    /// Short Korean label for the status bar.
    pub fn label(&self) -> String {
        match self {
            ColorInfo::AssumedSrgb => "색 프로파일 없음(sRGB로 표시)".into(),
            ColorInfo::EmbeddedSrgb => "sRGB".into(),
            ColorInfo::Converted(name) => format!("{name} → sRGB"),
            ColorInfo::Ignored(why) => format!("색 프로파일 무시: {why}"),
        }
    }
}

/// Converts `img` in place from the embedded `icc` profile to sRGB.
pub fn to_srgb(img: &mut RgbaImage, icc: Option<&[u8]>) -> ColorInfo {
    let Some(icc) = icc else { return ColorInfo::AssumedSrgb };
    let source = match Profile::new_icc(icc) {
        Ok(p) => p,
        Err(_) => return ColorInfo::Ignored("읽을 수 없는 ICC".into()),
    };
    if source.color_space() != ColorSpaceSignature::RgbData {
        return ColorInfo::Ignored(format!("{:?}", source.color_space()));
    }
    let name = source
        .info(InfoType::Description, Locale::none())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ICC".into());
    if is_srgb_name(&name) {
        return ColorInfo::EmbeddedSrgb;
    }
    let target = Profile::new_srgb();
    let transform: Transform<[u8; 4], [u8; 4], lcms2::GlobalContext, lcms2::DisallowCache> =
        match Transform::new_flags_context(
            lcms2::GlobalContext::new(),
            &source,
            PixelFormat::RGBA_8,
            &target,
            PixelFormat::RGBA_8,
            Intent::Perceptual,
            Flags::NO_CACHE,
        ) {
            Ok(t) => t,
            Err(_) => return ColorInfo::Ignored("변환을 만들 수 없음".into()),
        };

    // Split rows across threads; NO_CACHE makes the transform shareable.
    let (pixels, _) = img.as_mut().as_chunks_mut::<4>();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    let chunk = pixels.len().div_ceil(threads).max(1);
    let transform = &transform;
    std::thread::scope(|scope| {
        for part in pixels.chunks_mut(chunk) {
            scope.spawn(move || transform.transform_in_place(part));
        }
    });
    ColorInfo::Converted(name)
}

fn is_srgb_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("srgb") || n.contains("iec61966-2.1") || n.contains("iec 61966-2-1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms2::{CIExyY, CIExyYTRIPLE, ToneCurve};

    /// Builds a Display P3-like profile (P3 primaries, D65, sRGB-like gamma).
    fn p3_profile() -> Vec<u8> {
        let white = CIExyY { x: 0.3127, y: 0.3290, Y: 1.0 };
        let primaries = CIExyYTRIPLE {
            Red: CIExyY { x: 0.680, y: 0.320, Y: 1.0 },
            Green: CIExyY { x: 0.265, y: 0.690, Y: 1.0 },
            Blue: CIExyY { x: 0.150, y: 0.060, Y: 1.0 },
        };
        let curve = ToneCurve::new(2.2);
        let p = Profile::new_rgb(&white, &primaries, &[&curve, &curve, &curve]).unwrap();
        p.icc().unwrap()
    }

    #[test]
    fn no_profile_is_left_alone() {
        let mut img = RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        assert_eq!(to_srgb(&mut img, None), ColorInfo::AssumedSrgb);
        assert_eq!(img.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }

    #[test]
    fn p3_red_becomes_out_of_srgb_red() {
        // Pure P3 red is more saturated than sRGB red, so after conversion
        // it clips to (255, ~0, ~0); a P3 mid green loses its red channel.
        let icc = p3_profile();
        let mut img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 200, 0, 128]));
        let info = to_srgb(&mut img, Some(&icc));
        assert!(matches!(info, ColorInfo::Converted(_)), "{info:?}");
        let px = img.get_pixel(3, 3).0;
        assert_eq!(px[0], 0, "red channel {px:?}");
        assert!(px[1] > 200, "P3 green should map to a brighter sRGB green: {px:?}");
        assert_eq!(px[3], 128, "alpha is kept");
    }

    #[test]
    fn garbage_profile_is_ignored() {
        let mut img = RgbaImage::new(1, 1);
        assert!(matches!(to_srgb(&mut img, Some(b"not an icc")), ColorInfo::Ignored(_)));
    }
}
