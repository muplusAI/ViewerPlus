// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Opening files from Finder on macOS (double-click, "Open With", dropping
//! on the Dock icon). macOS does not pass such files on the command line: it
//! sends `application:openURLs:` to the application delegate. winit 0.30 has
//! no API for it, so the method is added to winit's delegate class at start-up,
//! before the event loop runs.

// Calling the Objective-C runtime needs unsafe code; kept to this module.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::sel;
use objc2_foundation::{NSArray, NSURL};

static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static HANDLER: Mutex<Option<fn(PathBuf)>> = Mutex::new(None);

unsafe extern "C-unwind" fn open_urls(_this: &AnyObject, _cmd: Sel, _app: &AnyObject, urls: &NSArray<NSURL>) {
    let paths: Vec<PathBuf> =
        urls.iter().filter_map(|url| url.path()).map(|p| PathBuf::from(p.to_string())).collect();
    // Open the first one; Viewer+ shows a whole folder anyway.
    let Some(path) = paths.into_iter().next() else { return };
    let handler = *HANDLER.lock().unwrap_or_else(|e| e.into_inner());
    match handler {
        Some(open) => {
            let _ = slint::invoke_from_event_loop(move || open(path));
        }
        None => PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(path),
    }
}

/// Adds the handler to winit's application delegate. Call after the window
/// (and so the event loop) is created and before `run()`.
pub fn install() {
    let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else {
        eprintln!("open files: winit application delegate not found");
        return;
    };
    let imp: unsafe extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>) = open_urls;
    // SAFETY: the type encoding "v@:@@" matches the function: returns void,
    // takes self, _cmd and two objects (NSApplication, NSArray<NSURL>).
    unsafe {
        let imp: Imp = std::mem::transmute(imp);
        objc2::ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            sel!(application:openURLs:),
            imp,
            c"v@:@@".as_ptr(),
        );
    }
}

/// Starts delivering files to `open` (on the UI thread). Returns files that
/// arrived before this, typically the one Finder launched the app with.
pub fn take_and_listen(open: fn(PathBuf)) -> Option<PathBuf> {
    *HANDLER.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).drain(..).next()
}
