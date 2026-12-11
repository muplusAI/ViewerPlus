// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Reading the ICC profile of the monitor the window is on (colour
//! management stage 2, spike criterion 4).
//!
//! - Windows: the profile assigned in Colour Management (`GetICMProfileW`).
//! - macOS: the display's ColorSync profile (`CGDisplayCopyColorSpace`).
//! - Linux and others: not yet; images are shown as sRGB.
//!
//! `VIEWERPLUS_DISPLAY_ICC=/path/to/profile.icc` overrides the detection on
//! every OS, for testing.

use slint::winit_030::winit::monitor::MonitorHandle;
use viewerplus_core::DisplayProfile;

/// Identifies a monitor cheaply, so the profile is only re-read when the
/// window moves to a different one.
pub fn monitor_key(monitor: &MonitorHandle) -> String {
    format!("{:?}|{:?}|{:?}", monitor.name(), monitor.position(), monitor.size())
}

/// The monitor profile, or `None` when it is unknown or sRGB.
pub fn profile_for(monitor: Option<&MonitorHandle>) -> Option<DisplayProfile> {
    let icc = match std::env::var_os("VIEWERPLUS_DISPLAY_ICC") {
        Some(path) => std::fs::read(path).ok(),
        None => monitor.and_then(platform_icc),
    }?;
    DisplayProfile::from_icc(icc)
}

#[cfg(target_os = "macos")]
fn platform_icc(monitor: &MonitorHandle) -> Option<Vec<u8>> {
    use objc2_core_graphics::{CGColorSpace, CGDisplayCopyColorSpace};
    use slint::winit_030::winit::platform::macos::MonitorHandleExtMacOS;

    let space = CGDisplayCopyColorSpace(monitor.native_id());
    CGColorSpace::icc_data(Some(&space)).map(|data| data.to_vec())
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn platform_icc(monitor: &MonitorHandle) -> Option<Vec<u8>> {
    use slint::winit_030::winit::platform::windows::MonitorHandleExtWindows;
    use windows_sys::Win32::Graphics::Gdi::{CreateDCW, DeleteDC};
    use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;

    let device: Vec<u16> = monitor.native_id().encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `device` is a NUL-terminated UTF-16 string that outlives the
    // calls; the DC is deleted before returning; the buffer passed to the
    // second GetICMProfileW call has the length the first call reported.
    let path = unsafe {
        let hdc = CreateDCW(device.as_ptr(), device.as_ptr(), std::ptr::null(), std::ptr::null());
        if hdc.is_null() {
            return None;
        }
        let mut len = 0u32;
        GetICMProfileW(hdc, &mut len, std::ptr::null_mut());
        let mut buffer = vec![0u16; len.max(1) as usize];
        let ok = len > 0 && GetICMProfileW(hdc, &mut len, buffer.as_mut_ptr()) != 0;
        DeleteDC(hdc);
        if !ok {
            return None;
        }
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    };
    std::fs::read(path).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn platform_icc(_monitor: &MonitorHandle) -> Option<Vec<u8>> {
    None
}
