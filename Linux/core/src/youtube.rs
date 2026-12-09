//! Port of the parts of `Sources/Search/YouTubeAds.swift` that
//! run in Search's own world: the ad skipper (an ad that plays
//! all the same goes by muted, at its own speed) and the
//! settings-menu sheet (YouTubeMenus). The network rules are in
//! `shield`.
//!
//! The page script (`YouTubeAds.page`, which rewrites the
//! player's own requests and JSON in the page's world before
//! its scripts run) is not ported: WebKitGTK 6.0 has no
//! page-world scripting at all — user scripts and
//! `evaluate_javascript` only run in isolated worlds (probed
//! live: no world name reaches the page's global). It lands
//! with the WebProcessExtension infrastructure, as the
//! extension host does.

/// Where the scripts work. Exact hosts: accounts.youtube.com
/// and the like are YouTube's but have no player.
pub const HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtube-nocookie.com",
    "www.youtube-nocookie.com",
];

const SKIPPER_TEMPLATE: &str = include_str!("../js/youtube-skipper-script.js");

fn host_list(hosts: &[&str]) -> String {
    serde_json::to_string(hosts).unwrap_or_else(|_| "[]".to_string())
}

/// The skipper (YouTubeAds.skipper), for these hosts: in
/// Search's world, at document start, in every frame.
pub fn skipper_script(hosts: &[&str]) -> String {
    SKIPPER_TEMPLATE.replace("__HOSTS_JSON__", &host_list(hosts))
}

/// YouTube's settings menu stops at its end instead of
/// scrolling the page on (YouTubeMenus): one sheet, in
/// Search's world, whatever Shield's state.
pub fn menus_script(hosts: &[&str]) -> String {
    format!(
        "(function () {{\n  if ({hosts}).indexOf(location.hostname) < 0) return;\n{SHEETS}\n  window.__officeSheet('office-youtube-menus', '.ytp-settings-menu .ytp-panel, .ytp-settings-menu .ytp-panel-menu {{ overscroll-behavior: contain; }}');\n}})();",
        hosts = host_list(hosts),
        SHEETS = crate::curtain::SHEETS_JS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipper_carries_the_hosts_and_the_hold() {
        let script = skipper_script(HOSTS);
        assert!(script.contains("\"youtube.com\""));
        assert!(script.contains("ad-showing"));
        assert!(script.contains("video.muted = true"));
        assert!(!script.contains("__HOSTS_JSON__"));
    }

    #[test]
    fn menus_carries_the_sheet_and_the_hosts() {
        let script = menus_script(HOSTS);
        assert!(script.contains("office-youtube-menus"));
        assert!(script.contains("overscroll-behavior: contain"));
        assert!(script.contains("\"music.youtube.com\""));
        assert!(script.contains("__officeSheet"));
    }
}
