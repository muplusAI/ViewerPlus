// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! HEIC through ImageIO. Core Graphics applies the HEIF rotation and
//! converts the colours to sRGB while drawing into our buffer.
#![allow(unsafe_code)]

use std::path::Path;

use image::RgbaImage;
use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageSource, kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
};

use super::{HeifError, HeifImage, demultiply};

pub fn decode(path: &Path) -> Result<HeifImage, HeifError> {
    let data = std::fs::read(path).map_err(|e| HeifError::Failed(e.to_string()))?;
    let data = CFData::from_bytes(&data);
    // SAFETY: ImageIO and Core Graphics calls with valid, retained objects.
    // The bitmap context draws into `pixels`, which outlives the context and
    // is sized for `w * 4 * h` bytes.
    unsafe {
        let source = CGImageSource::with_data(&data, None).ok_or(HeifError::CodecMissing)?;
        if source.count() == 0 {
            return Err(HeifError::CodecMissing);
        }
        // A "thumbnail" without a size limit is the full image, with the
        // HEIF rotation and mirroring applied.
        let yes: &CFType = CFBoolean::new(true).as_ref();
        let keys: [&CFString; 2] =
            [kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform];
        let options: CFRetained<CFDictionary<CFString, CFType>> =
            CFDictionary::from_slices(&keys, &[yes, yes]);
        let index = source.primary_image_index();
        let image: CFRetained<CGImage> = source
            .thumbnail_at_index(index, Some(options.as_opaque()))
            .ok_or_else(|| HeifError::Failed("ImageIO could not decode the image".into()))?;
        let w = CGImage::width(Some(&image));
        let h = CGImage::height(Some(&image));
        if w == 0 || h == 0 || w > 65_535 || h > 65_535 {
            return Err(HeifError::Failed(format!("unexpected size {w} × {h}")));
        }
        let mut pixels = vec![0u8; w * h * 4];
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))
            .ok_or_else(|| HeifError::Failed("no sRGB colour space".into()))?;
        let ctx: CFRetained<CGContext> = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
        .ok_or_else(|| HeifError::Failed("could not create a bitmap".into()))?;
        let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
        CGContext::draw_image(Some(&ctx), rect, Some(&image));
        drop(ctx);
        demultiply(&mut pixels);
        let rgba = RgbaImage::from_raw(w as u32, h as u32, pixels)
            .ok_or_else(|| HeifError::Failed("size mismatch".into()))?;
        Ok(HeifImage { rgba, icc: None })
    }
}
