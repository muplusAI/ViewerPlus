// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Interface language (FR-UI-05). The source text is English. Korean comes
//! from `lang/ko/LC_MESSAGES/viewerplus-app.po`, the same file Slint bundles
//! for the `@tr()` strings in `app.slint`, so translators edit one file.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::settings::LanguageSetting;

static KOREAN: AtomicBool = AtomicBool::new(false);
const KO_PO: &str = include_str!("../lang/ko/LC_MESSAGES/viewerplus-app.po");

/// English phrases that the core library puts into labels (format names,
/// colour labels, errors). [`localize`] swaps them in place.
const CORE_PHRASES: &[&str] = &[
    "Display P3 (no profile, setting)",
    "no profile (not converted)",
    "colour management off",
    "colour profile ignored: ",
    "cannot build the conversion",
    "unreadable ICC",
    "sRGB (no profile)",
    "embedded preview",
    "developed",
    " drawing)",
    "35mm equiv.",
    "monitor: ",
    "→ monitor",
    "Only JPEG files are supported for now",
    "Cannot read the file: ",
    "Cannot decode the image: ",
    "Cannot open the RAW file: ",
    "Unsupported format",
];

fn korean_table() -> &'static HashMap<String, String> {
    static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();
    TABLE.get_or_init(|| parse_po(KO_PO))
}

/// Reads `msgid`/`msgstr` pairs (contexts and plurals are not used here).
fn parse_po(text: &str) -> HashMap<String, String> {
    fn unquote(s: &str) -> String {
        let s = s.trim();
        let inner = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or("");
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        }
        out
    }
    let mut table = HashMap::new();
    let (mut id, mut value) = (String::new(), String::new());
    let mut field: Option<bool> = None; // Some(true) = msgid, Some(false) = msgstr
    let mut flush = |id: &mut String, value: &mut String| {
        if !id.is_empty() && !value.is_empty() {
            table.insert(std::mem::take(id), std::mem::take(value));
        }
        id.clear();
        value.clear();
    };
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("msgid ") {
            flush(&mut id, &mut value);
            id = unquote(rest);
            field = Some(true);
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            value = unquote(rest);
            field = Some(false);
        } else if line.starts_with('"') {
            match field {
                Some(true) => id.push_str(&unquote(line)),
                Some(false) => value.push_str(&unquote(line)),
                None => {}
            }
        } else if line.is_empty() || line.starts_with("msgctxt") || line.starts_with('#') {
            field = None;
        }
    }
    flush(&mut id, &mut value);
    table
}

/// Whether "follow the system" means Korean on this computer.
pub fn system_is_korean() -> bool {
    sys_locale::get_locales().next().is_some_and(|l| l.to_lowercase().starts_with("ko"))
}

/// Switches both the Rust strings and the Slint `@tr()` strings.
pub fn apply(setting: LanguageSetting) {
    let korean = match setting {
        LanguageSetting::Korean => true,
        LanguageSetting::English => false,
        LanguageSetting::System => system_is_korean(),
    };
    KOREAN.store(korean, Ordering::Relaxed);
    if let Err(e) = slint::select_bundled_translation(if korean { "ko" } else { "en" }) {
        eprintln!("language: {e}");
    }
}

pub fn is_korean() -> bool {
    KOREAN.load(Ordering::Relaxed)
}

/// Translates a fixed English text.
pub fn t(english: &str) -> &str {
    if !is_korean() {
        return english;
    }
    korean_table().get(english).map_or(english, |s| s.as_str())
}

/// Translates, then fills `{name}` placeholders.
pub fn tf(english: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut text = t(english).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), &value.to_string());
    }
    text
}

/// Translates the known English phrases inside text that the core library built.
pub fn localize(text: &str) -> String {
    if !is_korean() {
        return text.to_string();
    }
    let mut out = text.to_string();
    for phrase in CORE_PHRASES {
        if out.contains(phrase) {
            out = out.replace(phrase, t(phrase));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn po_parses_and_covers_core_phrases() {
        let table = parse_po(KO_PO);
        assert!(table.len() > 100, "{} entries", table.len());
        for phrase in CORE_PHRASES {
            assert!(table.contains_key(*phrase), "missing Korean for {phrase:?}");
        }
    }

    #[test]
    fn escapes_and_multiline() {
        let t = parse_po("msgid \"\"\n\"a \\\"b\\\"\\n\"\nmsgstr \"가\"\n\nmsgid \"x\"\nmsgstr \"\"\n");
        assert_eq!(t.get("a \"b\"\n").map(String::as_str), Some("가"));
        assert!(!t.contains_key("x"), "untranslated entries are skipped");
    }
}
