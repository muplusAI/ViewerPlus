// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Photo metadata for the info panel (FR-META-01/02): camera, exposure,
//! capture time and GPS position, read from EXIF with kamadak-exif
//! (BSD-2-Clause). Works for JPEG, TIFF, PNG, WebP, HEIF/AVIF and
//! TIFF-based RAW files (DNG, NEF, CR2, ARW, …).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use exif::{Exif, In, Tag, Value};

/// GPS position in decimal degrees (south and west negative).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gps {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude: Option<f64>,
}

impl Gps {
    /// "37.56650° N, 126.97800° E"
    pub fn label(&self) -> String {
        let ns = if self.latitude >= 0.0 { "N" } else { "S" };
        let ew = if self.longitude >= 0.0 { "E" } else { "W" };
        format!("{:.5}° {ns}, {:.5}° {ew}", self.latitude.abs(), self.longitude.abs())
    }

    /// OpenStreetMap link, only opened when the user asks (FR-META-02).
    pub fn map_url(&self) -> String {
        format!(
            "https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}",
            lat = self.latitude,
            lon = self.longitude
        )
    }
}

/// What the info panel shows. Every field is optional: most files have only
/// some of them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub exposure: Option<String>,
    pub iso: Option<String>,
    /// Capture time as written by the camera ("2026-05-01 12:34:56"); EXIF
    /// usually has no time zone.
    pub taken: Option<String>,
    pub software: Option<String>,
    pub gps: Option<Gps>,
    /// Every EXIF field as (name, value), for the full metadata view.
    pub fields: Vec<(String, String)>,
}

impl Metadata {
    pub fn has_camera_info(&self) -> bool {
        self.camera.is_some() || self.exposure.is_some() || self.taken.is_some()
    }
}

/// Reads the metadata of `path`. Files without EXIF give an empty result.
pub fn read_metadata(path: &Path) -> Metadata {
    let Ok(file) = File::open(path) else { return Metadata::default() };
    match exif::Reader::new().read_from_container(&mut BufReader::new(file)) {
        Ok(exif) => from_exif(&exif),
        Err(_) => Metadata::default(),
    }
}

/// Capture time only, for sorting by date taken: "2026-05-01 12:34:56".
pub fn read_taken(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut BufReader::new(file)).ok()?;
    taken(&exif)
}

fn from_exif(exif: &Exif) -> Metadata {
    let make = text(exif, Tag::Make);
    let model = text(exif, Tag::Model);
    // Many cameras repeat the brand in the model ("Canon" + "Canon EOS R5").
    let camera = match (make, model) {
        (Some(make), Some(model)) if model.to_lowercase().starts_with(&make.to_lowercase()) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => make.or(model),
    };
    let focal_length = rational(exif, Tag::FocalLength).map(|f| {
        let mm = trim_float(f, 1);
        match exif.get_field(Tag::FocalLengthIn35mmFilm, In::PRIMARY).and_then(|f| f.value.get_uint(0)) {
            Some(eq) if eq > 0 && format!("{eq}") != mm => format!("{mm} mm (35mm equiv. {eq} mm)"),
            _ => format!("{mm} mm"),
        }
    });
    let aperture =
        rational(exif, Tag::FNumber).filter(|f| *f > 0.0).map(|f| format!("f/{}", trim_float(f, 1)));
    let exposure = exif.get_field(Tag::ExposureTime, In::PRIMARY).and_then(|f| match &f.value {
        Value::Rational(v) if !v.is_empty() && v[0].denom != 0 && v[0].num != 0 => {
            let secs = v[0].to_f64();
            Some(if secs >= 1.0 {
                format!("{} s", trim_float(secs, 1))
            } else {
                format!("1/{} s", (1.0 / secs).round() as u64)
            })
        }
        _ => None,
    });
    let iso = exif
        .get_field(Tag::PhotographicSensitivity, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .map(|v| format!("ISO {v}"));
    let fields = exif
        .fields()
        .filter(|f| f.ifd_num == In::PRIMARY && f.tag != Tag::MakerNote)
        .map(|f| (f.tag.to_string(), f.display_value().with_unit(exif).to_string()))
        .filter(|(_, v)| v.len() < 200)
        .collect();
    Metadata {
        camera,
        lens: text(exif, Tag::LensModel),
        focal_length,
        aperture,
        exposure,
        iso,
        taken: taken(exif),
        software: text(exif, Tag::Software),
        gps: gps(exif),
        fields,
    }
}

fn taken(exif: &Exif) -> Option<String> {
    let raw = text(exif, Tag::DateTimeOriginal).or_else(|| text(exif, Tag::DateTime))?;
    // "2026:05:01 12:34:56" → "2026-05-01 12:34:56"
    let b = raw.as_bytes();
    if b.len() >= 19 && b[4] == b':' && b[7] == b':' {
        Some(format!("{}-{}-{}", &raw[0..4], &raw[5..7], &raw[8..19]))
    } else {
        Some(raw)
    }
}

fn text(exif: &Exif, tag: Tag) -> Option<String> {
    let field = exif.get_field(tag, In::PRIMARY)?;
    match &field.value {
        Value::Ascii(parts) => {
            let s = parts
                .iter()
                .map(|p| String::from_utf8_lossy(p).trim().to_string())
                .collect::<Vec<_>>()
                .join(" ");
            let s = s.trim().to_string();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    }
}

fn rational(exif: &Exif, tag: Tag) -> Option<f64> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) if !v.is_empty() && v[0].denom != 0 => Some(v[0].to_f64()),
        _ => None,
    }
}

fn trim_float(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn gps(exif: &Exif) -> Option<Gps> {
    let coord = |tag: Tag, ref_tag: Tag, negative: u8| -> Option<f64> {
        let Value::Rational(v) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
        if v.len() < 3 || v.iter().any(|r| r.denom == 0) {
            return None;
        }
        let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let sign = match &exif.get_field(ref_tag, In::PRIMARY)?.value {
            Value::Ascii(a) if a.first().and_then(|s| s.first()) == Some(&negative) => -1.0,
            _ => 1.0,
        };
        Some(deg * sign)
    };
    let latitude = coord(Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')?;
    let longitude = coord(Tag::GPSLongitude, Tag::GPSLongitudeRef, b'W')?;
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }
    let altitude = rational(exif, Tag::GPSAltitude).map(|a| {
        let below =
            exif.get_field(Tag::GPSAltitudeRef, In::PRIMARY).and_then(|f| f.value.get_uint(0)) == Some(1);
        if below { -a } else { a }
    });
    Some(Gps { latitude, longitude, altitude })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, Rational};

    fn ascii(tag: Tag, s: &str) -> Field {
        Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![s.as_bytes().to_vec()]) }
    }

    fn rat(tag: Tag, v: &[(u32, u32)]) -> Field {
        Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Rational(v.iter().map(|&(num, denom)| Rational { num, denom }).collect()),
        }
    }

    /// Writes a JPEG with the given EXIF fields.
    pub(crate) fn jpeg_with_exif(path: &Path, fields: &[Field]) {
        let mut writer = Writer::new();
        for f in fields {
            writer.push_field(f);
        }
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();
        let tiff = tiff.into_inner();
        let mut jpeg = Vec::new();
        image::RgbImage::new(16, 16)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .unwrap();
        // Insert APP1 "Exif\0\0" + TIFF right after SOI.
        let mut out = jpeg[..2].to_vec();
        let len = (tiff.len() + 8) as u16;
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&jpeg[2..]);
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn camera_exposure_and_gps() {
        let path = std::env::temp_dir().join(format!("vp-meta-{}.jpg", std::process::id()));
        jpeg_with_exif(
            &path,
            &[
                ascii(Tag::Make, "Canon"),
                ascii(Tag::Model, "Canon EOS R5"),
                ascii(Tag::DateTimeOriginal, "2026:05:01 12:34:56"),
                rat(Tag::FNumber, &[(18, 10)]),
                rat(Tag::ExposureTime, &[(1, 250)]),
                rat(Tag::FocalLength, &[(50, 1)]),
                Field {
                    tag: Tag::PhotographicSensitivity,
                    ifd_num: In::PRIMARY,
                    value: Value::Short(vec![400]),
                },
                ascii(Tag::GPSLatitudeRef, "N"),
                rat(Tag::GPSLatitude, &[(37, 1), (33, 1), (5994, 100)]),
                ascii(Tag::GPSLongitudeRef, "W"),
                rat(Tag::GPSLongitude, &[(122, 1), (25, 1), (0, 1)]),
            ],
        );
        let m = read_metadata(&path);
        std::fs::remove_file(&path).ok();
        assert_eq!(m.camera.as_deref(), Some("Canon EOS R5"));
        assert_eq!(m.aperture.as_deref(), Some("f/1.8"));
        assert_eq!(m.exposure.as_deref(), Some("1/250 s"));
        assert_eq!(m.focal_length.as_deref(), Some("50 mm"));
        assert_eq!(m.iso.as_deref(), Some("ISO 400"));
        assert_eq!(m.taken.as_deref(), Some("2026-05-01 12:34:56"));
        let gps = m.gps.expect("gps");
        assert!((gps.latitude - 37.566_65).abs() < 1e-4);
        assert!((gps.longitude + 122.416_67).abs() < 1e-4);
        assert!(gps.label().ends_with("W"));
        assert!(!m.fields.is_empty());
    }

    #[test]
    fn no_exif_is_empty() {
        let path = std::env::temp_dir().join(format!("vp-meta-none-{}.png", std::process::id()));
        image::RgbImage::new(4, 4).save(&path).unwrap();
        let m = read_metadata(&path);
        std::fs::remove_file(&path).ok();
        assert_eq!(m, Metadata::default());
    }
}
