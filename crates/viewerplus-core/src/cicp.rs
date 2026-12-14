// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Colour information that is not an ICC profile (FR-COLOR-01, plan 3-7):
//! coding-independent code points (CICP, ITU-T H.273) in PNG `cICP` and AVIF
//! `colr`/`nclx`, the PNG `sRGB` chunk, and ICC profiles inside AVIF `colr`.
//! Everything is turned into an ICC profile so `color::convert` handles it.

use lcms2::{CIExyY, CIExyYTRIPLE, Locale, MLU, Profile, Tag, TagSignature, ToneCurve};

/// Builds an ICC profile for CICP colour primaries and transfer
/// characteristics. `None` for combinations that cannot be shown correctly
/// yet (HDR PQ/HLG, unknown codes): the image is then treated as untagged.
pub fn icc_from_cicp(primaries: u16, transfer: u16) -> Option<Vec<u8>> {
    let curve = match transfer {
        // BT.709 / BT.601 / BT.2020 SDR and sRGB: shown with the sRGB curve,
        // as browsers do.
        1 | 6 | 13 | 14 | 15 => Curve::Srgb,
        4 => Curve::Gamma(2.2),
        5 => Curve::Gamma(2.8),
        8 => Curve::Linear,
        _ => return None,
    };
    let (name, red, green, blue) = match primaries {
        1 => ("sRGB", (0.640, 0.330), (0.300, 0.600), (0.150, 0.060)),
        12 => ("Display P3", (0.680, 0.320), (0.265, 0.690), (0.150, 0.060)),
        9 => ("BT.2020", (0.708, 0.292), (0.170, 0.797), (0.131, 0.046)),
        _ => return None,
    };
    if primaries == 1 && curve == Curve::Srgb {
        return Profile::new_srgb().icc().ok();
    }
    let white = CIExyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let xy = |(x, y): (f64, f64)| CIExyY { x, y, Y: 1.0 };
    let triple = CIExyYTRIPLE { Red: xy(red), Green: xy(green), Blue: xy(blue) };
    let tone = match curve {
        Curve::Srgb => {
            ToneCurve::new_parametric(4, &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045]).ok()?
        }
        Curve::Gamma(g) => ToneCurve::new(g),
        Curve::Linear => ToneCurve::new(1.0),
    };
    let mut profile = Profile::new_rgb(&white, &triple, &[&tone, &tone, &tone]).ok()?;
    let label = match curve {
        Curve::Srgb => name.to_string(),
        Curve::Gamma(g) => format!("{name} (gamma {g})"),
        Curve::Linear => format!("{name} (linear)"),
    };
    let mut desc = MLU::new(1);
    desc.set_text(&label, Locale::none());
    profile.write_tag(TagSignature::ProfileDescriptionTag, Tag::MLU(&desc));
    profile.icc().ok()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Curve {
    Srgb,
    Gamma(f64),
    Linear,
}

/// Colour from PNG chunks before the image data: `cICP` wins over `sRGB`
/// (PNG 3rd edition). `iCCP` is read by the decoder itself.
pub fn png_color(data: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 8; // signature
    let mut srgb = false;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body = data.get(pos + 8..pos + 8 + len)?;
        match kind {
            b"cICP" if len >= 2 => return icc_from_cicp(u16::from(body[0]), u16::from(body[1])),
            b"sRGB" => srgb = true,
            b"IDAT" | b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    if srgb { Profile::new_srgb().icc().ok() } else { None }
}

/// Colour from an AVIF (HEIF) container: the `colr` property, either an
/// embedded ICC profile (`prof`/`rICC`) or CICP codes (`nclx`).
pub fn avif_color(data: &[u8]) -> Option<Vec<u8>> {
    let meta = find_box(data, b"meta")?;
    let meta = meta.get(4..)?; // full box: version + flags
    let iprp = find_box(meta, b"iprp")?;
    let ipco = find_box(iprp, b"ipco")?;
    let mut nclx = None;
    for (kind, body) in boxes(ipco) {
        if kind != *b"colr" || body.len() < 4 {
            continue;
        }
        match &body[..4] {
            b"prof" | b"rICC" => return Some(body[4..].to_vec()),
            b"nclx" if body.len() >= 8 && nclx.is_none() => {
                let p = u16::from_be_bytes([body[4], body[5]]);
                let t = u16::from_be_bytes([body[6], body[7]]);
                nclx = Some((p, t));
            }
            _ => {}
        }
    }
    let (p, t) = nclx?;
    icc_from_cicp(p, t)
}

/// Child boxes of an ISO-BMFF box body: (type, body).
fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        if data.len() < 8 {
            return None;
        }
        let size = u32::from_be_bytes(data[..4].try_into().ok()?) as u64;
        let kind: [u8; 4] = data[4..8].try_into().ok()?;
        let (header, size) = match size {
            0 => (8, data.len() as u64),
            1 if data.len() >= 16 => (16, u64::from_be_bytes(data[8..16].try_into().ok()?)),
            1 => return None,
            n => (8, n),
        };
        let size = usize::try_from(size).ok()?;
        if size < header || size > data.len() {
            return None;
        }
        let body = &data[header..size];
        data = &data[size..];
        Some((kind, body))
    })
}

fn find_box<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| k == kind).map(|(_, body)| body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(icc: &[u8]) -> String {
        let p = Profile::new_icc(icc).unwrap();
        p.info(lcms2::InfoType::Description, Locale::none()).unwrap_or_default()
    }

    #[test]
    fn cicp_profiles() {
        assert!(name(&icc_from_cicp(1, 13).unwrap()).to_lowercase().contains("srgb"));
        assert_eq!(name(&icc_from_cicp(12, 13).unwrap()), "Display P3");
        assert_eq!(name(&icc_from_cicp(9, 8).unwrap()), "BT.2020 (linear)");
        assert!(icc_from_cicp(9, 16).is_none(), "PQ is not supported yet");
        assert!(icc_from_cicp(22, 13).is_none());
    }

    fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = (body.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v.extend_from_slice(&[0; 4]); // CRC is not checked here
        v
    }

    #[test]
    fn png_chunks() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(chunk(b"IHDR", &[0; 13]));
        png.extend(chunk(b"sRGB", &[0]));
        let mut with_cicp = png.clone();
        with_cicp.extend(chunk(b"cICP", &[12, 13, 0, 1]));
        png.extend(chunk(b"IDAT", &[0; 4]));
        with_cicp.extend(chunk(b"IDAT", &[0; 4]));
        assert!(name(&png_color(&png).unwrap()).to_lowercase().contains("srgb"));
        assert_eq!(name(&png_color(&with_cicp).unwrap()), "Display P3");
        assert!(png_color(b"\x89PNG\r\n\x1a\n").is_none());
    }

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn avif_nclx() {
        let colr = bx(b"colr", &[b"nclx".as_slice(), &[0, 12, 0, 13, 0, 6, 0x80]].concat());
        let ipco = bx(b"ipco", &[bx(b"ispe", &[0; 12]), colr].concat());
        let meta = bx(b"meta", &[vec![0; 4], bx(b"hdlr", &[0; 20]), bx(b"iprp", &ipco)].concat());
        let file = [bx(b"ftyp", b"avifmif1"), meta, bx(b"mdat", &[1, 2, 3])].concat();
        assert_eq!(name(&avif_color(&file).unwrap()), "Display P3");
        assert!(avif_color(&bx(b"ftyp", b"avif")).is_none());
    }

    #[test]
    fn real_avif_sample_is_srgb() {
        let data =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/sample-8bit.avif")).unwrap();
        if let Some(icc) = avif_color(&data) {
            assert!(name(&icc).to_lowercase().contains("srgb"), "{}", name(&icc));
        }
    }
}
