// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Colour management with Little CMS (`lcms2`, MIT).
//!
//! Images are converted from their embedded ICC profile (sRGB when there is
//! none) to the profile of the monitor the window is on. When the monitor
//! profile is unknown or sRGB, images are converted to sRGB.

use image::RgbaImage;
use lcms2::{ColorSpaceSignature, Flags, InfoType, Intent, Locale, PixelFormat, Profile, Transform};

/// How images without an embedded profile are treated (FR-COLOR-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Untagged {
    /// The web and most cameras: assume sRGB (default).
    #[default]
    Srgb,
    /// Assume Display P3 (common for screenshots from Apple devices).
    DisplayP3,
    /// Send the values to the monitor unchanged.
    AsIs,
}

/// Colour management options chosen in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorSettings {
    /// Off: no conversion at all, pixel values go to the screen as stored (FR-COLOR-05).
    pub enabled: bool,
    pub untagged: Untagged,
}

impl Default for ColorSettings {
    fn default() -> Self {
        ColorSettings { enabled: true, untagged: Untagged::Srgb }
    }
}

static SETTINGS: std::sync::RwLock<ColorSettings> =
    std::sync::RwLock::new(ColorSettings { enabled: true, untagged: Untagged::Srgb });

/// Sets the options used by every later [`convert`] call.
pub fn set_settings(settings: ColorSettings) {
    *SETTINGS.write().unwrap_or_else(|e| e.into_inner()) = settings;
}

pub fn settings() -> ColorSettings {
    *SETTINGS.read().unwrap_or_else(|e| e.into_inner())
}

/// Display P3: P3 primaries, D65 white, sRGB transfer curve.
fn display_p3() -> Option<Profile> {
    use lcms2::{CIExyY, CIExyYTRIPLE, ToneCurve};
    let white = CIExyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let primaries = CIExyYTRIPLE {
        Red: CIExyY { x: 0.680, y: 0.320, Y: 1.0 },
        Green: CIExyY { x: 0.265, y: 0.690, Y: 1.0 },
        Blue: CIExyY { x: 0.150, y: 0.060, Y: 1.0 },
    };
    let curve =
        ToneCurve::new_parametric(4, &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045]).ok()?;
    Profile::new_rgb(&white, &primaries, &[&curve, &curve, &curve]).ok()
}

/// The ICC profile of the monitor the window is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayProfile {
    pub name: String,
    pub icc: Vec<u8>,
}

impl DisplayProfile {
    /// Parses a monitor profile. Returns `None` when it is unusable or plain
    /// sRGB (then converting to sRGB, the default, is already right).
    pub fn from_icc(icc: Vec<u8>) -> Option<Self> {
        let profile = Profile::new_icc(&icc).ok()?;
        if profile.color_space() != ColorSpaceSignature::RgbData {
            return None;
        }
        let name = profile_name(&profile);
        if is_srgb_name(&name) {
            return None;
        }
        Some(DisplayProfile { name, icc })
    }
}

/// Result of colour-managing one image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorInfo {
    /// What the image's colours were taken to be, e.g. "Display P3".
    pub source: String,
    /// What they were converted to: "sRGB" or the monitor profile name.
    pub target: String,
    pub converted: bool,
    /// Why an embedded profile was not used, if it was not.
    pub problem: Option<String>,
}

impl ColorInfo {
    pub fn assumed_srgb() -> Self {
        ColorInfo { source: "sRGB".into(), target: "sRGB".into(), converted: false, problem: None }
    }

    /// Short English label for the status bar (the app translates it).
    pub fn label(&self) -> String {
        let mut text =
            if self.converted { format!("{} → {}", self.source, self.target) } else { self.source.clone() };
        if let Some(p) = &self.problem {
            text.push_str(&format!(" (colour profile ignored: {p})"));
        }
        text
    }
}

/// Converts `img` in place from its embedded `icc` profile (sRGB when there
/// is none) to the monitor profile, or to sRGB when `display` is `None`.
pub fn convert(img: &mut RgbaImage, icc: Option<&[u8]>, display: Option<&DisplayProfile>) -> ColorInfo {
    convert_with(img, icc, display, settings())
}

/// [`convert`] with explicit options instead of the global settings.
pub fn convert_with(
    img: &mut RgbaImage,
    icc: Option<&[u8]>,
    display: Option<&DisplayProfile>,
    options: ColorSettings,
) -> ColorInfo {
    if !options.enabled {
        return ColorInfo {
            source: "colour management off".into(),
            target: "monitor".into(),
            converted: false,
            problem: None,
        };
    }
    let mut problem = None;
    let mut source = None;
    if let Some(icc) = icc {
        match Profile::new_icc(icc) {
            Ok(p) if p.color_space() == ColorSpaceSignature::RgbData => source = Some(p),
            Ok(p) => problem = Some(format!("{:?}", p.color_space())),
            Err(_) => problem = Some("unreadable ICC".into()),
        }
    }
    // No usable embedded profile: the "untagged" setting decides.
    let untagged = icc.is_none() || source.is_none();
    if untagged {
        match options.untagged {
            Untagged::Srgb => {}
            Untagged::DisplayP3 => source = display_p3(),
            Untagged::AsIs => {
                return ColorInfo {
                    source: "no profile (not converted)".into(),
                    target: "monitor".into(),
                    converted: false,
                    problem,
                };
            }
        }
    }
    let source_name = match &source {
        Some(_) if untagged => "Display P3 (no profile, setting)".into(),
        Some(p) => profile_name(p),
        None if icc.is_some() => "sRGB".into(),
        None => "sRGB (no profile)".into(),
    };
    let source_is_srgb = source.is_none() || is_srgb_name(&source_name);
    let target_name = display.map_or_else(|| "sRGB".to_string(), |d| format!("monitor: {}", d.name));
    let info = |converted| ColorInfo {
        source: source_name.clone(),
        target: target_name.clone(),
        converted,
        problem: problem.clone(),
    };

    // Nothing to do: sRGB image on an sRGB (or unknown) monitor.
    if source_is_srgb && display.is_none() {
        return info(false);
    }
    let source = match source {
        Some(p) if !source_is_srgb => p,
        _ => Profile::new_srgb(),
    };
    let target = match display.map(|d| Profile::new_icc(&d.icc)) {
        Some(Ok(p)) => p,
        Some(Err(_)) | None => Profile::new_srgb(),
    };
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
            Err(_) => {
                return ColorInfo { problem: Some("cannot build the conversion".into()), ..info(false) };
            }
        };

    // Split pixels across threads; NO_CACHE makes the transform shareable.
    let (pixels, _) = img.as_mut().as_chunks_mut::<4>();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    let chunk = pixels.len().div_ceil(threads).max(1);
    let transform = &transform;
    std::thread::scope(|scope| {
        for part in pixels.chunks_mut(chunk) {
            scope.spawn(move || transform.transform_in_place(part));
        }
    });
    info(true)
}

fn profile_name(p: &Profile) -> String {
    let name = p
        .info(InfoType::Description, Locale::none())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ICC".into());
    match jxl_encoding(&name) {
        Some(("Srgb", "Srgb")) => "sRGB".into(),
        Some((primaries, transfer)) => format!("{primaries} ({transfer})"),
        None => name,
    }
}

/// JPEG XL decoders describe the profiles they synthesise as
/// `Rgb_<intent>_<white point>_<primaries>_<transfer>`, e.g.
/// `Rgb_Relative_D65_Srgb_Srgb`. Returns (primaries, transfer).
fn jxl_encoding(name: &str) -> Option<(&str, &str)> {
    let parts: Vec<&str> = name.split('_').collect();
    match parts.as_slice() {
        ["Rgb", _, _, primaries, transfer] => Some((primaries, transfer)),
        _ => None,
    }
}

fn is_srgb_name(name: &str) -> bool {
    // "P3 (Srgb)" has the sRGB curve but wider primaries: not sRGB.
    if name.ends_with(')') {
        return false;
    }
    let n = name.to_ascii_lowercase();
    n.contains("srgb") || n.contains("iec61966-2.1") || n.contains("iec 61966-2-1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jxl_profile_names() {
        assert_eq!(jxl_encoding("Rgb_Relative_D65_Srgb_Srgb"), Some(("Srgb", "Srgb")));
        assert_eq!(jxl_encoding("Display P3"), None);
        assert!(!is_srgb_name("P3 (Srgb)"));
        assert!(is_srgb_name("sRGB IEC61966-2.1"));
    }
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
    fn untagged_and_off_settings() {
        let red = image::Rgba([255, 0, 0, 255]);
        let opts = |enabled, untagged| ColorSettings { enabled, untagged };
        let mut img = RgbaImage::from_pixel(1, 1, red);
        let info = convert_with(&mut img, None, None, opts(true, Untagged::DisplayP3));
        assert!(info.converted && info.source.starts_with("Display P3"));
        assert_eq!(img.get_pixel(0, 0)[0], 255);
        assert!(img.get_pixel(0, 0)[1] < 10, "P3 red clips to sRGB red: {:?}", img.get_pixel(0, 0));

        let mut img = RgbaImage::from_pixel(1, 1, image::Rgba([0, 200, 0, 255]));
        let info = convert_with(&mut img, Some(&p3_profile()), None, opts(false, Untagged::Srgb));
        assert!(!info.converted);
        assert_eq!(img.get_pixel(0, 0).0, [0, 200, 0, 255]);

        let info = convert_with(&mut img, None, None, opts(true, Untagged::AsIs));
        assert!(!info.converted);
    }

    #[test]
    fn no_profile_is_left_alone() {
        let mut img = RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let info = convert(&mut img, None, None);
        assert!(!info.converted);
        assert_eq!(img.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }

    #[test]
    fn p3_red_becomes_out_of_srgb_red() {
        // Pure P3 red is more saturated than sRGB red, so after conversion
        // it clips to (255, ~0, ~0); a P3 mid green loses its red channel.
        let icc = p3_profile();
        let mut img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 200, 0, 128]));
        let info = convert(&mut img, Some(&icc), None);
        assert!(info.converted, "{info:?}");
        let px = img.get_pixel(3, 3).0;
        assert_eq!(px[0], 0, "red channel {px:?}");
        assert!(px[1] > 200, "P3 green should map to a brighter sRGB green: {px:?}");
        assert_eq!(px[3], 128, "alpha is kept");
    }

    #[test]
    fn garbage_profile_is_ignored() {
        let mut img = RgbaImage::new(1, 1);
        let info = convert(&mut img, Some(b"not an icc"), None);
        assert!(!info.converted && info.problem.is_some());
    }

    #[test]
    fn srgb_image_on_p3_monitor_is_desaturated() {
        // An sRGB image shown on a P3 monitor must be converted, otherwise it
        // looks oversaturated: pure sRGB red is not pure P3 red.
        let display = DisplayProfile::from_icc(p3_profile()).expect("P3 is a usable monitor profile");
        let mut img = RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        let info = convert(&mut img, None, Some(&display));
        assert!(info.converted);
        let px = img.get_pixel(0, 0).0;
        assert!(px[0] < 255 && px[1] > 0, "sRGB red inside P3 gamut: {px:?}");
    }

    #[test]
    fn srgb_monitor_profile_is_treated_as_default() {
        let srgb = Profile::new_srgb().icc().unwrap();
        assert!(DisplayProfile::from_icc(srgb).is_none());
    }
}
