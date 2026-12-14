// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! "Check for updates": asks GitHub Releases for the newest version. Runs
//! only when the user picks it in the menu, or at start-up if they turned
//! that on in Settings › Privacy (off by default). Nothing else is sent: the
//! request carries no identifier besides the app's name and version.

use semver::Version;
use serde::Deserialize;

const RELEASES_URL: &str = "https://api.github.com/repos/muplusAI/ViewerPlus/releases?per_page=20";

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateResult {
    UpToDate,
    Available { version: String, url: String },
}

/// The version of this build.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version is semver")
}

/// Blocking network call; run it off the UI thread.
pub fn check() -> Result<UpdateResult, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .user_agent(concat!("ViewerPlus/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let body = agent
        .get(RELEASES_URL)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let releases: Vec<Release> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(newest(&releases, &current_version()))
}

/// Picks the newest published release above `current`. Pre-releases count
/// only while the running version is itself a pre-release (beta users get
/// the next beta; stable users only stable versions).
fn newest(releases: &[Release], current: &Version) -> UpdateResult {
    let on_prerelease = !current.pre.is_empty();
    releases
        .iter()
        .filter(|r| !r.draft && (on_prerelease || !r.prerelease))
        .filter_map(|r| Version::parse(r.tag_name.trim_start_matches('v')).ok().map(|v| (v, r)))
        .filter(|(v, _)| v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map_or(UpdateResult::UpToDate, |(v, r)| UpdateResult::Available {
            version: v.to_string(),
            url: r.html_url.clone(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str, prerelease: bool) -> Release {
        Release { tag_name: tag.into(), html_url: format!("https://x/{tag}"), draft: false, prerelease }
    }

    #[test]
    fn picks_newest_allowed() {
        let list = [rel("v0.9.0-beta.1", true), rel("v0.9.0-beta.2", true), rel("v0.8.0", false)];
        let beta1 = Version::parse("0.9.0-beta.1").unwrap();
        assert_eq!(
            newest(&list, &beta1),
            UpdateResult::Available { version: "0.9.0-beta.2".into(), url: "https://x/v0.9.0-beta.2".into() }
        );
        // A stable user ignores betas.
        assert_eq!(newest(&list, &Version::parse("0.8.0").unwrap()), UpdateResult::UpToDate);
        // 1.0.0 is newer than every 0.9 beta.
        let list = [rel("v1.0.0", false), rel("v0.9.0-beta.3", true)];
        assert!(
            matches!(newest(&list, &beta1), UpdateResult::Available { version, .. } if version == "1.0.0")
        );
        assert_eq!(newest(&[], &beta1), UpdateResult::UpToDate);
    }

    #[test]
    fn parses_github_json() {
        let json = r#"[{"tag_name":"v0.9.0-beta.2","html_url":"https://github.com/r","draft":false,"prerelease":true,"assets":[]}]"#;
        let list: Vec<Release> = serde_json::from_str(json).unwrap();
        assert_eq!(list[0].tag_name, "v0.9.0-beta.2");
    }
}
