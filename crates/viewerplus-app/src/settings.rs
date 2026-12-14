// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! User settings, saved as JSON in the OS config folder
//! (Windows `%APPDATA%\ViewerPlus\config`, macOS
//! `~/Library/Application Support/ViewerPlus`, Linux `~/.config/viewerplus`).
//!
//! Unknown or missing fields fall back to defaults, so older and newer
//! versions can share one file.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Background {
    #[default]
    Checker,
    Black,
    Gray,
    White,
}

impl Background {
    pub fn next(self) -> Self {
        match self {
            Background::Checker => Background::Black,
            Background::Black => Background::Gray,
            Background::Gray => Background::White,
            Background::White => Background::Checker,
        }
    }

    /// Index used by the UI (`background-mode` in app.slint).
    pub fn ui_index(self) -> i32 {
        match self {
            Background::Checker => 0,
            Background::Black => 1,
            Background::Gray => 2,
            Background::White => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Background::Checker => "배경: 체커보드",
            Background::Black => "배경: 검정",
            Background::Gray => "배경: 회색",
            Background::White => "배경: 흰색",
        }
    }
}

/// Window placement in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window: Option<WindowPlacement>,
    pub background: Background,
    /// Keep the zoom level when moving to the next image instead of fitting.
    pub keep_zoom: bool,
    /// Going past the last image wraps to the first one.
    pub wrap_around: bool,
    pub toolbar_visible: bool,
    /// Info panel shown (I). The design keeps it closed at first.
    pub panel_open: bool,
    pub sort: SortKeySetting,
    pub sort_descending: bool,
}

/// Folder sort order as stored in settings.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SortKeySetting {
    #[default]
    Name,
    Modified,
    Taken,
    Size,
    Kind,
}

impl SortKeySetting {
    pub fn to_core(self) -> viewerplus_core::folder::SortKey {
        use viewerplus_core::folder::SortKey;
        match self {
            SortKeySetting::Name => SortKey::Name,
            SortKeySetting::Modified => SortKey::Modified,
            SortKeySetting::Taken => SortKey::Taken,
            SortKeySetting::Size => SortKey::Size,
            SortKeySetting::Kind => SortKey::Kind,
        }
    }

    pub fn from_index(i: usize) -> Self {
        [
            SortKeySetting::Name,
            SortKeySetting::Modified,
            SortKeySetting::Taken,
            SortKeySetting::Size,
            SortKeySetting::Kind,
        ]
        .get(i)
        .copied()
        .unwrap_or_default()
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            window: None,
            background: Background::Checker,
            keep_zoom: false,
            wrap_around: true,
            toolbar_visible: true,
            panel_open: false,
            sort: SortKeySetting::Name,
            sort_descending: false,
        }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "ViewerPlus").map(|d| d.config_dir().join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Writes to a temporary file first so a crash never leaves half a file.
    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        let Some(dir) = path.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let Ok(json) = serde_json::to_vec_pretty(self) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_unknown_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"background":"white","from-the-future":1}"#).unwrap();
        assert_eq!(s.background, Background::White);
        assert!(s.wrap_around);
        assert!(s.window.is_none());
    }

    #[test]
    fn round_trip() {
        let s = Settings {
            window: Some(WindowPlacement { x: -10, y: 20, width: 800, height: 600, maximized: true }),
            keep_zoom: true,
            ..Settings::default()
        };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn background_cycles() {
        let mut b = Background::Checker;
        for _ in 0..4 {
            b = b.next();
        }
        assert_eq!(b, Background::Checker);
    }
}
