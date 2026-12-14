// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Content of the settings page (UI 10.3): categories, the cards in each,
//! search across all of them, and what each choice changes in `Settings`.

use crate::settings::{Background, LanguageSetting, Settings, ThemeSetting, UntaggedSetting};

pub const CATEGORIES: [&str; 6] = ["일반", "보기", "색 관리", "단축키", "개인정보", "정보"];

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
    options: &[&'static str],
    selected: usize,
) -> Card {
    Card {
        category,
        id,
        title: title.into(),
        desc: desc.into(),
        options: options.to_vec(),
        selected,
        action: "",
    }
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

/// Every card, in page order.
pub fn all_cards(s: &Settings, page: &PageInfo) -> Vec<Card> {
    let on_off = |b: bool| if b { 0 } else { 1 };
    let monitor = match &page.monitor_profile {
        Some(name) => format!("지금 모니터: {name}"),
        None => "지금 모니터: sRGB(또는 알 수 없음)".to_string(),
    };
    let mut cards = vec![
        choice(0, "theme", "테마", "기본은 다크입니다", &["다크", "라이트", "OS 따르기"], s.theme as usize),
        choice(
            0,
            "language",
            "언어 / Language",
            "시스템 언어가 한국어가 아니면 영어로 보입니다",
            &["시스템 따르기", "한국어", "English"],
            s.language as usize,
        ),
        choice(
            0,
            "toolbar",
            "도구 막대",
            "꺼 두면 창 버튼만 보이고 이미지가 꽉 찹니다 (Tab 또는 T로 전환)",
            &["켜짐", "꺼짐"],
            on_off(s.toolbar_visible),
        ),
        choice(0, "panel", "정보 패널", "오른쪽 정보 패널 (I)", &["열기", "닫기"], on_off(s.panel_open)),
        choice(0, "strip", "썸네일 줄", "아래 썸네일 줄 (F)", &["보이기", "숨기기"], on_off(s.strip_visible)),
        choice(
            1,
            "background",
            "이미지 배경",
            "테마와 따로 정합니다. 투명 부분은 체커보드로 보입니다 (B)",
            &["체커보드", "검정", "회색", "흰색"],
            s.background.ui_index() as usize,
        ),
        choice(
            1,
            "open_zoom",
            "처음 열 때 배율",
            "",
            &["창에 맞춤", "100%"],
            usize::from(s.open_actual_size),
        ),
        choice(
            1,
            "keep_zoom",
            "다음 사진에서 배율 유지",
            "켜면 확대한 배율 그대로 다음 사진을 봅니다 (K)",
            &["켜짐", "꺼짐"],
            on_off(s.keep_zoom),
        ),
        choice(
            1,
            "wrap",
            "마지막 사진 다음",
            "폴더 끝에서 처음으로 돌아갈지 정합니다",
            &["처음으로", "멈추기"],
            on_off(s.wrap_around),
        ),
        choice(
            2,
            "color",
            "색 관리",
            "끄면 파일의 색 값을 그대로 화면에 보냅니다",
            &["켜짐", "꺼짐"],
            on_off(s.color_managed),
        ),
        choice(
            2,
            "monitor",
            "모니터 색 프로파일로 변환",
            &monitor,
            &["모니터 프로파일", "sRGB로만"],
            on_off(s.use_monitor_profile),
        ),
        choice(
            2,
            "untagged",
            "프로파일 없는 이미지",
            "색 프로파일이 들어 있지 않은 이미지를 어떻게 볼지 정합니다",
            &["sRGB로 간주", "Display P3로 간주", "변환 안 함"],
            s.untagged as usize,
        ),
    ];
    for (keys, what) in [
        ("Ctrl+O · 끌어다 놓기", "열기"),
        ("← → · PageUp/PageDown · Space", "이전 / 다음 사진"),
        ("Home / End", "첫 / 마지막 사진"),
        ("Ctrl+0 / Ctrl+1 / + −", "창에 맞춤 / 100% / 확대·축소"),
        ("R / L · H / V", "회전 · 뒤집기 (보기만)"),
        ("Space · , .", "움직이는 이미지: 재생·일시정지 · 프레임 이동"),
        ("I · F · Tab(T)", "정보 패널 · 썸네일 줄 · 도구 막대"),
        ("B · K", "배경 바꾸기 · 배율 유지"),
        ("F2", "이름 바꾸기"),
        ("Enter · F11", "전체 화면"),
        ("Ctrl+,", "설정"),
    ] {
        cards.push(info(3, "shortcut", what, keys));
    }
    cards.push(info(
        4,
        "network",
        "인터넷 접속",
        "이 앱은 스스로 인터넷에 접속하지 않습니다. 업데이트 확인도 하지 않으며, '지도에서 보기'는 누를 때만 브라우저를 엽니다.",
    ));
    cards.push(action(
        4,
        "clear_thumbs",
        "썸네일 캐시",
        &format!("폴더를 빨리 열기 위해 저장한 작은 그림: {}", crate::format_bytes(page.cache_bytes)),
        "지우기",
    ));
    cards.push(info(
        5,
        "version",
        &format!("뷰어+ (Viewer+) {}", env!("CARGO_PKG_VERSION")),
        "무료 오픈소스 · GPL-3.0-or-later · 후원으로 운영합니다",
    ));
    cards.push(action(5, "source", "소스 코드", "github.com/muplusAI/ViewerPlus", "열기"));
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
                || CATEGORIES[c.category].contains(q.as_str())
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
        let found = visible_cards(all_cards(&s, &page()), 0, "배경");
        assert!(found.iter().any(|c| c.id == "background"));
        let general = visible_cards(all_cards(&s, &page()), 0, "");
        assert!(general.iter().all(|c| c.category == 0));
        assert!(visible_cards(all_cards(&s, &page()), 0, "없는말").is_empty());
    }
}
