// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! UI-independent core of ViewerPlus (뷰어+).
//!
//! Everything here is plain Rust with no UI dependency so that it can be unit
//! tested on every CI runner and reused if the UI toolkit changes after the
//! spike (Slint is Plan A, Qt 6 is Plan B).

pub mod anim;
pub mod cicp;
pub mod color;
pub mod decode;
pub mod fileops;
pub mod folder;
pub mod formats;
pub mod heif;
pub mod metadata;
pub mod preview;
pub mod pyramid;
pub mod raw;
pub mod strip;
pub mod thumbnail;
pub mod view;

pub use color::DisplayProfile;
pub use decode::{DecodeError, LoadedImage, load_image};
pub use folder::{is_supported, sibling_images};
pub use image;
pub use pyramid::{Pyramid, Transform};
pub use view::{PixelRect, RenderPlan, ViewState, Viewport};
