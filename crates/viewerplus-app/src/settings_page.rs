// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Content of the settings page (UI 10.3): categories, the cards in each,
//! search across all of them, and what each choice changes in `Settings`.

use crate::i18n::{t, tf};
use crate::settings::{Background, LanguageSetting, Settings, ThemeSetting, UntaggedSetting};

pub const CATEGORIES: [&str; 6] = ["General", "View", "Colour", "Shortcuts", "Privacy", "About"];

/// Category names in the current language.
pub fn category_names() -> Vec<&'static str> {
    CATEGORIES.iter().map(|c| t(c)).collect()
}

/// One card, independent of Slint so it can be tested.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub category: usize,
    pub id: &'static str,
    pub title: String,
    pub desc: String,
    pub options: Vec<&'static str>,
    pub selected: usize,
    pub action: &'static str,
}

fn choice(
    category: usize,
    id: &'static str,
    title: &str,
    desc: &str,
    options: Vec<&'static str>,
    selected: usize,
) -> Card {
    Card { category, id, title: title.into(), desc: desc.into(), options, selected, action: "" }
}

fn info(category: usize, id: &'static str, title: &str, desc: &str) -> Card {
    Card { category, id, title: title.into(), desc: desc.into(), options: vec![], selected: 0, action: "" }
}

fn action(category: usize, id: &'static str, title: &str, desc: &str, label: &'static str) -> Card {
    Card { action: label, ..info(category, id, title, desc) }
}

/// Facts shown on the page that are not settings.
pub struct PageInfo {
    pub monitor_profile: Option<String>,
    pub cache_bytes: u64,
}

/// Every card, in page order, in the current language.
pub fn all_cards(s: &Settings, page: &PageInfo) -> Vec<Card> {
    let on_off = |b: bool| if b { 0 } else { 1 };
    let opts = |list: &[&'static str]| -> Vec<&'static str> { list.iter().map(|o| t(o)).collect() };
    let on_off_opts = || opts(&["On", "Off"]);
    let monitor = match &page.monitor_profile {
        Some(name) => tf("This monitor: {name}", &[("name", name)]),
        None => t("This monitor: sRGB (or unknown)").to_string(),
    };
    let mut cards = vec![
        choice(
            0,
            "theme",
            t("Theme"),
            t("Dark by default"),
            opts(&["Dark", "Light", "Follow OS"]),
            s.theme as usize,
        ),
        choice(
            0,
            "language",
            "Language / 언어",
            t("Follows the system: Korean on Korean systems, English otherwise"),
            vec![t("Follow system"), "한국어", "English"],
            s.language as usize,
        ),
        choice(
            0,
            "toolbar",
            t("Toolbar"),
            t("When off, only the window buttons show and the image fills the window (Tab or T)"),
            on_off_opts(),
            on_off(s.toolbar_visible),
        ),
        choice(
            0,
            "panel",
            t("Info panel"),
            t("Info panel on the right (I)"),
            opts(&["Open", "Closed"]),
            on_off(s.panel_open),
        ),
        choice(
            0,
            "strip",
            t("Thumbnail strip"),
            t("Thumbnail strip at the bottom (F)"),
            opts(&["Show", "Hide"]),
            on_off(s.strip_visible),
        ),
        choice(
            1,
            "background",
            t("Image background"),
            t("Set apart from the theme. Transparent areas show a checkerboard (B)"),
            opts(&["Checkerboard", "Black", "Grey", "White"]),
            s.background.ui_index() as usize,
        ),
        choice(
            1,
            "open_zoom",
            t("Zoom when opening"),
            "",
            opts(&["Fit to window", "100%"]),
            usize::from(s.open_actual_size),
        ),
        choice(
            1,
            "keep_zoom",
            t("Keep zoom for the next image"),
            t("When on, the next image opens at the same zoom (K)"),
            on_off_opts(),
            on_off(s.keep_zoom),
        ),
        choice(
            1,
            "wrap",
            t("After the last image"),
            t("Whether to go back to the first image at the end of the folder"),
            opts(&["Back to first", "Stop"]),
            on_off(s.wrap_around),
        ),
        choice(
            2,
            "color",
            t("Colour management"),
            t("When off, the file's colour values go to the screen unchanged"),
            on_off_opts(),
            on_off(s.color_managed),
        ),
        choice(
            2,
            "monitor",
            t("Convert to the monitor profile"),
            &monitor,
            opts(&["Monitor profile", "sRGB only"]),
            on_off(s.use_monitor_profile),
        ),
        choice(
            2,
            "untagged",
            t("Images without a profile"),
            t("How to show images that carry no colour profile"),
            opts(&["Treat as sRGB", "Treat as Display P3", "Do not convert"]),
            s.untagged as usize,
        ),
    ];
    for (keys, what) in [
        ("Ctrl+O · Drag and drop", "Open"),
        ("← → · PageUp/PageDown · Space", "Previous / next image"),
        ("Home / End", "First / last image"),
        ("Ctrl+0 / Ctrl+1 / + -", "Fit / 100% / zoom in·out"),
        ("R / L · H / V", "Rotate · flip (view only)"),
        ("Space · , .", "Animations: play·pause · step frames"),
        ("I · F · Tab(T)", "Info panel · thumbnail strip · toolbar"),
        ("B · K", "Change background · keep zoom"),
        ("F2", "Rename"),
        ("Ctrl+S · F8 · F7", "Save rotation · copy · move"),
        ("Delete · Ctrl+E", "Trash · show in folder"),
        ("Ctrl+C · Ctrl+Shift+C", "Copy image · copy path"),
        ("Enter · F11", "Full screen"),
        ("Ctrl+,", "Settings"),
    ] {
        cards.push(info(3, "shortcut", t(what), t(keys)));
    }
    cards.push(info(
        4,
        "network",
        t("Internet access"),
        t("This app goes online only when you ask: 'Check for updates' in the menu, and 'View on map', which opens your browser."),
    ));
    cards.push(choice(
        4,
        "auto_update",
        t("Check for updates at start-up"),
        t("Asks GitHub once when the app starts. Off by default."),
        on_off_opts(),
        on_off(s.check_updates_at_start),
    ));
    cards.push(action(
        4,
        "clear_thumbs",
        t("Thumbnail cache"),
        &tf(
            "Small pictures saved to open folders faster: {size}",
            &[("size", &crate::format_bytes(page.cache_bytes))],
        ),
        t("Clear"),
    ));
    cards.push(info(
        5,
        "version",
        &format!("{} {}", t("Viewer+"), env!("CARGO_PKG_VERSION")),
        t("Free and open source · GPL-3.0-or-later · funded by donations"),
    ));
    cards.push(action(5, "source", t("Source code"), "github.com/muplusAI/ViewerPlus", t("Open")));
    cards.push(action(
        5,
        "licenses",
        t("Open source licences"),
        t("Viewer+ is built on open source libraries. Their licences are listed here."),
        t("View"),
    ));
    cards
}

/// The cards to show: a search looks in every category, otherwise only the chosen one.
pub fn visible_cards(cards: Vec<Card>, category: usize, query: &str) -> Vec<Card> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return cards.into_iter().filter(|c| c.category == category).collect();
    }
    cards
        .into_iter()
        .filter(|c| {
            c.title.to_lowercase().contains(&q)
                || c.desc.to_lowercase().contains(&q)
                || c.options.iter().any(|o| o.to_lowercase().contains(&q))
                || t(CATEGORIES[c.category]).to_lowercase().contains(q.as_str())
        })
        .collect()
}

/// Applies a choice to the settings. Returns false for unknown ids.
pub fn apply_choice(s: &mut Settings, id: &str, index: usize) -> bool {
    let on = index == 0;
    match id {
        "theme" => s.theme = [ThemeSetting::Dark, ThemeSetting::Light, ThemeSetting::System][index.min(2)],
        "language" => {
            s.language =
                [LanguageSetting::System, LanguageSetting::Korean, LanguageSetting::English][index.min(2)]
        }
        "toolbar" => s.toolbar_visible = on,
        "panel" => s.panel_open = on,
        "strip" => s.strip_visible = on,
        "background" => {
            s.background =
                [Background::Checker, Background::Black, Background::Gray, Background::White][index.min(3)]
        }
        "open_zoom" => s.open_actual_size = index == 1,
        "keep_zoom" => s.keep_zoom = on,
        "wrap" => s.wrap_around = on,
        "auto_update" => s.check_updates_at_start = on,
        "color" => s.color_managed = on,
        "monitor" => s.use_monitor_profile = on,
        "untagged" => {
            s.untagged =
                [UntaggedSetting::Srgb, UntaggedSetting::DisplayP3, UntaggedSetting::AsIs][index.min(2)]
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The installers register every extension the app opens.
    #[test]
    fn installers_list_all_extensions() {
        let iss = include_str!("../../../packaging/windows/viewerplus.iss");
        let all =
            viewerplus_core::folder::SUPPORTED_EXTENSIONS.iter().chain(viewerplus_core::raw::RAW_EXTENSIONS);
        for ext in all {
            assert!(
                iss.contains(&format!("Classes\\.{ext}\\OpenWithProgids")),
                "{ext} missing in viewerplus.iss"
            );
        }
    }

    fn page() -> PageInfo {
        PageInfo { monitor_profile: None, cache_bytes: 0 }
    }

    #[test]
    fn selections_reflect_settings_and_round_trip() {
        let mut s = Settings::default();
        let ids: Vec<&str> =
            all_cards(&s, &page()).iter().filter(|c| !c.options.is_empty()).map(|c| c.id).collect();
        for id in ids {
            let card = all_cards(&s, &page()).into_iter().find(|c| c.id == id).unwrap();
            let last = card.options.len() - 1;
            assert!(apply_choice(&mut s, id, last), "{id}");
            let again = all_cards(&s, &page()).into_iter().find(|c| c.id == id).unwrap();
            assert_eq!(again.selected, last, "{id} shows the new choice");
        }
        assert!(!s.toolbar_visible && !s.color_managed && s.open_actual_size);
        assert_eq!(s.theme, ThemeSetting::System);
    }

    #[test]
    fn search_spans_categories() {
        let s = Settings::default();
        let found = visible_cards(all_cards(&s, &page()), 0, "background");
        assert!(found.iter().any(|c| c.id == "background"));
        let general = visible_cards(all_cards(&s, &page()), 0, "");
        assert!(general.iter().all(|c| c.category == 0));
        assert!(visible_cards(all_cards(&s, &page()), 0, "no such words").is_empty());
    }
}
