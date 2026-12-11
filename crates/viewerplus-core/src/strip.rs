// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Removing location or all metadata from JPEG files without re-encoding
//! the picture (FR-META-03), saved safely (FR-EDIT-03): the new file is
//! written next to the original and renamed over it only when complete, so
//! a crash or power cut leaves the original untouched.

use std::path::Path;

/// What to remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripMode {
    /// GPS position only (EXIF GPS block, and XMP if it mentions GPS).
    Location,
    /// EXIF, XMP, IPTC and comments. The colour profile and the picture's
    /// orientation are kept, so the photo still looks the same.
    All,
}

pub fn can_strip(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "jfif"))
}

/// Removes metadata from the JPEG at `path`, replacing the file safely.
pub fn strip_metadata(path: &Path, mode: StripMode) -> Result<(), String> {
    if !can_strip(path) {
        return Err("지금은 JPEG 파일만 정리할 수 있습니다 / Only JPEG files are supported for now".into());
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let out = strip_jpeg(&data, mode)?;
    safe_replace(path, &out)
}

/// Writes `bytes` to a temporary file beside `path`, flushes it to disk and
/// renames it over `path`.
pub fn safe_replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let dir = crate::folder::folder_of(path);
    let name = path.file_name().ok_or("no file name")?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.viewerplus-tmp"));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // Keep the original's permissions.
        if let Ok(meta) = std::fs::metadata(path) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| e.to_string())
}

/// Returns a copy of the JPEG `data` with metadata removed. Image data is
/// copied byte for byte.
pub fn strip_jpeg(data: &[u8], mode: StripMode) -> Result<Vec<u8>, String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG file".into());
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..2]);
    let mut at = 2;
    let mut orientation = None;
    let mut wrote_orientation = false;
    loop {
        if at + 4 > data.len() || data[at] != 0xFF {
            return Err("damaged JPEG structure".into());
        }
        let marker = data[at + 1];
        // Fill bytes.
        if marker == 0xFF {
            at += 1;
            continue;
        }
        // Start of scan: the rest is image data, copied unchanged.
        if marker == 0xDA {
            if mode == StripMode::All
                && !wrote_orientation
                && let Some(o) = orientation.filter(|&o| o != 1)
            {
                out.extend_from_slice(&orientation_app1(o));
            }
            out.extend_from_slice(&data[at..]);
            return Ok(out);
        }
        let len = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        let end = at + 2 + len;
        if len < 2 || end > data.len() {
            return Err("damaged JPEG segment".into());
        }
        let segment = &data[at..end];
        let body = &segment[4..];
        let is_exif = marker == 0xE1 && body.starts_with(b"Exif\0\0");
        let is_xmp = marker == 0xE1 && body.starts_with(b"http://ns.adobe.com/xap/1.0/");
        let keep = match mode {
            StripMode::Location => {
                if is_exif {
                    let mut seg = segment.to_vec();
                    clear_gps(&mut seg[10..]);
                    out.extend_from_slice(&seg);
                    false
                } else {
                    !(is_xmp && contains(body, b"GPS"))
                }
            }
            StripMode::All => {
                if is_exif {
                    orientation = read_orientation(&body[6..]);
                    // Put the orientation-only EXIF where the old one was.
                    if let Some(o) = orientation.filter(|&o| o != 1) {
                        out.extend_from_slice(&orientation_app1(o));
                        wrote_orientation = true;
                    }
                }
                // Keep JFIF (APP0), ICC profile (APP2), Adobe colour info
                // (APP14) and everything that is not metadata.
                !(matches!(marker, 0xE1 | 0xED | 0xFE) || (0xE3..=0xEC).contains(&marker))
            }
        };
        if keep {
            out.extend_from_slice(segment);
        }
        at = end;
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

struct Tiff<'a> {
    data: &'a [u8],
    le: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at + 2)?;
        Some(if self.le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at + 4)?;
        let a = [b[0], b[1], b[2], b[3]];
        Some(if self.le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    }
}

fn tiff(data: &[u8]) -> Option<Tiff<'_>> {
    let le = match data.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    Some(Tiff { data, le })
}

/// Finds `tag` in IFD0; returns the entry's offset.
fn find_ifd0_entry(t: &Tiff, tag: u16) -> Option<usize> {
    let ifd = t.u32(4)? as usize;
    let count = t.u16(ifd)? as usize;
    (0..count).map(|i| ifd + 2 + i * 12).find(|&e| t.u16(e) == Some(tag))
}

fn read_orientation(tiff_data: &[u8]) -> Option<u16> {
    let t = tiff(tiff_data)?;
    let e = find_ifd0_entry(&t, 0x0112)?;
    t.u16(e + 8)
}

fn type_size(kind: u16) -> usize {
    match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => 1,
    }
}

/// Empties the GPS IFD of an EXIF TIFF block in place: its values are
/// zeroed and its entry count set to 0. Offsets elsewhere stay valid, so
/// maker notes and the thumbnail are untouched.
fn clear_gps(tiff_data: &mut [u8]) {
    let (gps_ifd, le) = {
        let Some(t) = tiff(tiff_data) else { return };
        let Some(e) = find_ifd0_entry(&t, 0x8825) else { return };
        let Some(offset) = t.u32(e + 8) else { return };
        (offset as usize, t.le)
    };
    let mut wipe: Vec<(usize, usize)> = Vec::new();
    {
        let t = Tiff { data: tiff_data, le };
        let Some(count) = t.u16(gps_ifd) else { return };
        for i in 0..count as usize {
            let e = gps_ifd + 2 + i * 12;
            let (Some(kind), Some(n), Some(value)) = (t.u16(e + 2), t.u32(e + 4), t.u32(e + 8)) else {
                return;
            };
            let size = type_size(kind).saturating_mul(n as usize);
            if size > 4 {
                wipe.push((value as usize, size));
            }
            wipe.push((e, 12));
        }
    }
    for (at, len) in wipe {
        if let Some(bytes) = tiff_data.get_mut(at..at.saturating_add(len)) {
            bytes.fill(0);
        }
    }
    if let Some(count) = tiff_data.get_mut(gps_ifd..gps_ifd + 2) {
        count.fill(0);
    }
}

/// A minimal EXIF APP1 segment holding only the orientation.
fn orientation_app1(orientation: u16) -> Vec<u8> {
    let mut tiff = b"MM\0\x2a\0\0\0\x08".to_vec();
    tiff.extend_from_slice(&1u16.to_be_bytes()); // one entry
    tiff.extend_from_slice(&0x0112u16.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&orientation.to_be_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
    let mut seg = vec![0xFF, 0xE1];
    seg.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
    seg.extend_from_slice(b"Exif\0\0");
    seg.extend_from_slice(&tiff);
    seg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::read_metadata;
    use exif::{Field, In, Rational, Tag, Value};

    fn sample(path: &Path) {
        let ascii = |tag, s: &str| Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![s.into()]) };
        let rat = |tag, v: &[(u32, u32)]| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Rational(v.iter().map(|&(num, denom)| Rational { num, denom }).collect()),
        };
        crate::metadata::tests::jpeg_with_exif(
            path,
            &[
                ascii(Tag::Model, "Phone"),
                Field { tag: Tag::Orientation, ifd_num: In::PRIMARY, value: Value::Short(vec![6]) },
                ascii(Tag::GPSLatitudeRef, "N"),
                rat(Tag::GPSLatitude, &[(37, 1), (33, 1), (0, 1)]),
                ascii(Tag::GPSLongitudeRef, "E"),
                rat(Tag::GPSLongitude, &[(126, 1), (58, 1), (0, 1)]),
            ],
        );
    }

    fn image_data(bytes: &[u8]) -> &[u8] {
        let sos = bytes.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
        &bytes[sos..]
    }

    #[test]
    fn removes_location_only() {
        let path = std::env::temp_dir().join(format!("vp-strip-gps-{}.jpg", std::process::id()));
        sample(&path);
        let before = std::fs::read(&path).unwrap();
        assert!(read_metadata(&path).gps.is_some());
        strip_metadata(&path, StripMode::Location).unwrap();
        let after = std::fs::read(&path).unwrap();
        let m = read_metadata(&path);
        std::fs::remove_file(&path).ok();
        assert!(m.gps.is_none());
        assert_eq!(m.camera.as_deref(), Some("Phone"), "other fields stay");
        assert_eq!(before.len(), after.len(), "sizes unchanged, offsets stay valid");
        assert_eq!(image_data(&before), image_data(&after), "picture not re-encoded");
    }

    #[test]
    fn removes_everything_but_orientation() {
        let path = std::env::temp_dir().join(format!("vp-strip-all-{}.jpg", std::process::id()));
        sample(&path);
        let before = std::fs::read(&path).unwrap();
        strip_metadata(&path, StripMode::All).unwrap();
        let after = std::fs::read(&path).unwrap();
        let m = read_metadata(&path);
        let decoded = crate::load_image(&path, None).unwrap();
        std::fs::remove_file(&path).ok();
        assert!(m.gps.is_none() && m.camera.is_none());
        assert_eq!(
            m.fields,
            vec![("Orientation".to_string(), "row 0 at right and column 0 at top".to_string())]
        );
        assert_eq!(image_data(&before), image_data(&after));
        assert_eq!((decoded.width(), decoded.height()), (16, 16));
    }

    #[test]
    fn rejects_other_formats() {
        assert!(strip_metadata(Path::new("a.png"), StripMode::All).is_err());
        assert!(strip_jpeg(b"not a jpeg", StripMode::All).is_err());
    }
}
