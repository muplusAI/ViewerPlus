// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

fn main() {
    // Fluent widgets; dark or light is chosen at run time through
    // `Palette.color-scheme` to follow the theme setting.
    // `@tr()` strings are English; translations live in
    // lang/<language>/LC_MESSAGES/viewerplus-app.po (no context, so the Rust
    // side can read the same file, see src/i18n.rs).
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI should compile");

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
    println!("cargo:rerun-if-changed=lang");
}
