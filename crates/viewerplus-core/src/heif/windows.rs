// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! HEIC through the Windows Imaging Component.
#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use image::RgbaImage;
use windows::Win32::Foundation::{GENERIC_READ, RPC_E_CHANGED_MODE, WINCODEC_ERR_COMPONENTNOTFOUND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICColorContext, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICColorContextProfile,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::PCWSTR;

use super::{HeifError, HeifImage};

/// Media Foundation's "no decoder" error, seen when the HEIF extension is
/// installed but the HEVC extension is not.
const MF_E_TOPO_CODEC_NOT_FOUND: i32 = 0xC00D_5212_u32 as i32;

pub fn decode(path: &Path) -> Result<HeifImage, HeifError> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: plain COM calls with valid arguments; every interface pointer
    // is owned by the `windows` crate wrappers and released on drop. The
    // pixel buffer is sized for `stride * height` bytes.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(HeifError::Failed(format!("COM: {hr:?}")));
        }
        let map = |e: windows::core::Error| {
            let code = e.code();
            if code == WINCODEC_ERR_COMPONENTNOTFOUND || code.0 == MF_E_TOPO_CODEC_NOT_FOUND {
                HeifError::CodecMissing
            } else {
                HeifError::Failed(format!("{} (0x{:08X})", e.message(), code.0 as u32))
            }
        };
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(map)?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(map)?;
        let frame = decoder.GetFrame(0).map_err(map)?;
        let icc = color_profile(&factory, &frame);
        let converter = factory.CreateFormatConverter().map_err(map)?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(map)?;
        let (mut w, mut h) = (0u32, 0u32);
        converter.GetSize(&mut w, &mut h).map_err(map)?;
        let stride = w.checked_mul(4).ok_or_else(|| HeifError::Failed("too wide".into()))?;
        let len =
            (stride as usize).checked_mul(h as usize).ok_or_else(|| HeifError::Failed("too large".into()))?;
        let mut pixels = vec![0u8; len];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).map_err(map)?;
        let rgba = RgbaImage::from_raw(w, h, pixels).ok_or_else(|| HeifError::Failed("size".into()))?;
        Ok(HeifImage { rgba, icc })
    }
}

/// The embedded ICC profile, if the frame has one (iPhone photos are Display P3).
unsafe fn color_profile(
    factory: &IWICImagingFactory,
    frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode,
) -> Option<Vec<u8>> {
    // SAFETY: see `decode`; buffers are sized from the counts WIC reports.
    unsafe {
        let mut count = 0u32;
        frame.GetColorContexts(&mut [], &mut count).ok()?;
        if count == 0 {
            return None;
        }
        let mut contexts: Vec<Option<IWICColorContext>> =
            (0..count).map(|_| factory.CreateColorContext().ok()).collect();
        if contexts.iter().any(Option::is_none) {
            return None;
        }
        frame.GetColorContexts(&mut contexts, &mut count).ok()?;
        for ctx in contexts.iter().flatten() {
            if ctx.GetType().ok()? != WICColorContextProfile {
                continue;
            }
            let mut size = 0u32;
            ctx.GetProfileBytes(&mut [], &mut size).ok()?;
            let mut bytes = vec![0u8; size as usize];
            ctx.GetProfileBytes(&mut bytes, &mut size).ok()?;
            return Some(bytes);
        }
        None
    }
}
