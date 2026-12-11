// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

fn main() {
    slint_build::compile("ui/app.slint").expect("Slint UI should compile");

    // Embed the icon and version info in viewerplus.exe so Explorer and the
    // taskbar show it. Only when building for Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/viewerplus.ico")
            .set("ProductName", "뷰어+ (Viewer+)")
            .set("FileDescription", "뷰어+ (Viewer+) image viewer")
            .set("LegalCopyright", "GPL-3.0-or-later, ViewerPlus contributors");
        res.compile().expect("embed Windows resources");
    }
    println!("cargo:rerun-if-changed=../../assets/icon/viewerplus.ico");
}
