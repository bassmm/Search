//! The preferences Search on Linux keeps: appearance, search engine,
//! and the blocker toggle. A subset of the Mac app's `Prefs.swift`,
//! growing page by page with the settings window. Stored as one JSON
//! file beside the session, quarantined when it will not decode.

use crate::design::Look;
use crate::engine::Engine;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    /// Light, dark, or the system's own. The one choice that colours
    /// everything, as on the Mac.
    #[serde(default)]
    pub look: Look,
    #[serde(default)]
    pub engine: Engine,
    /// The custom engine's template as written. Only read when the
    /// engine is `Custom`.
    #[serde(default)]
    pub custom_engine: String,
    /// The built-in blocker, on unless turned off in Settings.
    #[serde(default = "default_true")]
    pub blocker_enabled: bool,
    /// Sites the blocker is paused on, by host.
    #[serde(default)]
    pub blocker_paused: Vec<String>,
    /// The bookmarks bar above the page. Off unless asked for, as
    /// in the Mac app's Settings.
    #[serde(default)]
    pub bookmarks_bar: bool,
    /// What a site may do, by origin and kind ("camera",
    /// "microphone", "location", "notifications"): true allows,
    /// false refuses; a missing kind asks next time. The Mac app's
    /// site card writes the same table.
    #[serde(default)]
    pub site_permissions: std::collections::BTreeMap<String, std::collections::BTreeMap<String, bool>>,
    /// Hosts that may play sound by themselves, by host. Missing
    /// means allowed, as on the Mac.
    #[serde(default)]
    pub autoplay: std::collections::BTreeMap<String, bool>,
    /// The page size remembered for each host, as a zoom level.
    #[serde(default)]
    pub zoom: std::collections::BTreeMap<String, f64>,
    /// Whether sites may ask to show notifications at all
    /// (Settings › Privacy on the Mac).
    #[serde(default = "default_true")]
    pub site_notifications: bool,
    /// Whether Wi-Fi that wants a sign-in first is noticed, and
    /// its login page offered (Settings › Privacy on the Mac,
    /// `network.captivePortal`). Off unless turned on: while off
    /// there is no watcher and no request.
    #[serde(default)]
    pub captive_portals: bool,
    /// Whether your own filter lists are compiled and enforced
    /// (Settings › Privacy on the Mac, `shield.custom`). Off
    /// unless turned on.
    #[serde(default)]
    pub custom_filters_enabled: bool,
    /// Lines written in Settings under My filters, in uBlock
    /// Origin or Adblock Plus syntax (`shield.myFilters`).
    #[serde(default)]
    pub my_filters: String,
    /// Filter subscription addresses (HTTPS only), as written
    /// (`shield.lists`).
    #[serde(default)]
    pub filter_lists: Vec<String>,
    /// When each subscription was last attempted, epoch seconds
    /// (`shield.listAttempts`): a list is refreshed daily.
    #[serde(default)]
    pub filter_attempts: std::collections::BTreeMap<String, f64>,
    /// Whether a sign-in that took is offered a kept password
    /// (Settings › Passwords on the Mac).
    #[serde(default = "default_true")]
    pub passwords_offer: bool,
    /// Whether kept passwords fill sign-in boxes.
    #[serde(default = "default_true")]
    pub passwords_fill: bool,
    /// Sites (registrable domains) whose save offer was refused
    /// with Never, so it is not made again.
    #[serde(default)]
    pub password_never: Vec<String>,
    /// Dusk: darken sites that have no dark look of their own,
    /// while the frame is dark (Settings › Appearance on the Mac).
    /// Off unless turned on.
    #[serde(default)]
    pub dusk: bool,
    /// Per-site Dusk choices that went against the measuring, by
    /// host (www stripped, like the curtain's hosts). A choice
    /// that agrees with the measuring is not kept.
    #[serde(default)]
    pub dusk_sites: std::collections::BTreeMap<String, bool>,
    /// Sites kept awake from their site card: never put to sleep,
    /// as on the Mac.
    #[serde(default)]
    pub awake_sites: Vec<String>,
    /// Whether tabs left alone are put to sleep at all
    /// (Settings › Tabs on the Mac). On unless turned off.
    #[serde(default = "default_true")]
    pub sleeps_tabs: bool,
    /// How soon tabs sleep, as chosen: "later", "normal", or
    /// "sooner" — the Mac's SleepPace raw values.
    #[serde(default = "default_pace")]
    pub sleep_pace: String,
    /// How long a tab left alone stays open before Search
    /// closes it itself (Closing.swift): "never" (the Mac's
    /// absent-pref default), "12h", "day", "week", or "month".
    #[serde(default = "default_tab_life")]
    pub tab_life: String,
    /// Spaces: separate sets of tabs, each with sign-ins of its
    /// own. Off unless turned on (Settings › General), as on
    /// the Mac; until then there is the one Personal space and
    /// nothing about it shows.
    #[serde(default)]
    pub spaces_on: bool,
    /// Where downloads are offered first, when chosen in
    /// Settings. Empty reads as ~/Downloads. A space with a
    /// folder of its own overrides this for its downloads.
    #[serde(default)]
    pub downloads_dir: String,
    /// Ask where a download goes (the Mac's "downloads.ask")
    /// instead of saving it straight into the downloads folder.
    #[serde(default)]
    pub asks_where_to_save: bool,
    /// Site shortcuts: a word typed before a search sends the
    /// words to that site instead of the default engine
    /// (Settings › General on the Mac and here).
    #[serde(default)]
    pub keywords: Vec<crate::keyword::Keyword>,
}

fn default_pace() -> String {
    "normal".to_string()
}

fn default_tab_life() -> String {
    "never".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            look: Look::System,
            engine: Engine::STANDARD,
            custom_engine: String::new(),
            blocker_enabled: true,
            blocker_paused: Vec::new(),
            bookmarks_bar: false,
            site_permissions: Default::default(),
            autoplay: Default::default(),
            zoom: Default::default(),
            site_notifications: true,
            captive_portals: false,
            custom_filters_enabled: false,
            my_filters: String::new(),
            filter_lists: Vec::new(),
            filter_attempts: Default::default(),
            passwords_offer: true,
            passwords_fill: true,
            password_never: Vec::new(),
            dusk: false,
            dusk_sites: Default::default(),
            awake_sites: Vec::new(),
            sleeps_tabs: true,
            sleep_pace: default_pace(),
            tab_life: default_tab_life(),
            spaces_on: false,
            downloads_dir: String::new(),
            asks_where_to_save: false,
            keywords: Vec::new(),
        }
    }
}

impl Prefs {
    pub fn load(path: &Path) -> Prefs {
        let Ok(bytes) = std::fs::read(path) else {
            return Prefs::default();
        };
        serde_json::from_slice::<Prefs>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Prefs::default()
        })
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    /// The search address template the current engine resolves to.
    pub fn search_template(&self) -> String {
        self.engine.template(&self.custom_engine)
    }

    pub fn blocker_paused_on(&self, host: &str) -> bool {
        crate::shield::is_paused(&self.blocker_paused, host)
    }

    /// What was decided for this origin and kind: `Some(true)`
    /// allowed, `Some(false)` refused, `None` not decided, so the
    /// site is asked.
    pub fn site_permission(&self, origin: &str, kind: &str) -> Option<bool> {
        self.site_permissions.get(origin).and_then(|kinds| kinds.get(kind).copied())
    }

    /// Decide for this origin and kind, or un-decide with `None`
    /// (the site card's Ask).
    pub fn set_site_permission(&mut self, origin: &str, kind: &str, value: Option<bool>) {
        match value {
            Some(allowed) => {
                self.site_permissions.entry(origin.to_string()).or_default().insert(kind.to_string(), allowed);
            }
            None => {
                if let Some(kinds) = self.site_permissions.get_mut(origin) {
                    kinds.remove(kind);
                }
            }
        }
    }

    /// Whether this host may play sound by itself. Allowed unless
    /// the card's switch was turned off for it.
    pub fn autoplay_allowed(&self, host: &str) -> bool {
        self.autoplay.get(host).copied().unwrap_or(true)
    }

    pub fn set_autoplay(&mut self, host: &str, allowed: bool) {
        self.autoplay.insert(host.to_string(), allowed);
    }

    /// The page size remembered for this host; 1.0 (actual size)
    /// when the site was never sized.
    pub fn zoom_for(&self, host: &str) -> f64 {
        self.zoom.get(host).copied().unwrap_or(1.0)
    }

    /// What was chosen for this host's Dusk, when it went against
    /// the measuring: `Some(true)` darkened by hand, `Some(false)`
    /// left alone by hand, `None` following the measuring.
    pub fn dusk_override(&self, host: &str) -> Option<bool> {
        self.dusk_sites.get(host).copied()
    }

    /// Record a Dusk choice for a host: darkened or not, against
    /// what the page measured (true when it measured light, the
    /// default taken for an unmeasured page). A choice that agrees
    /// with the measuring is not kept, as on the Mac.
    pub fn set_dusk_choice(&mut self, host: &str, darkened: bool, measured_light: bool) {
        match crate::dusk::choose(darkened, measured_light) {
            Some(value) => {
                self.dusk_sites.insert(host.to_string(), value);
            }
            None => {
                self.dusk_sites.remove(host);
            }
        }
    }

    /// Where a download is offered first: the space's folder
    /// when it has one, else Settings' folder, else ~/Downloads.
    pub fn folder_for_download(&self, space_folder: &str, home: &std::path::Path) -> std::path::PathBuf {
        if !space_folder.is_empty() {
            std::path::PathBuf::from(space_folder)
        } else if !self.downloads_dir.is_empty() {
            std::path::PathBuf::from(&self.downloads_dir)
        } else {
            home.join("Downloads")
        }
    }

    /// How long a tab may be left alone before it sleeps, in
    /// seconds: two hours Later, half an hour Normal, ten minutes
    /// Sooner — the Mac's SleepPace waits. An unrecognised pace
    /// reads as Normal.
    pub fn sleep_after_secs(&self) -> u64 {
        match self.sleep_pace.as_str() {
            "later" => 2 * 60 * 60,
            "sooner" => 10 * 60,
            _ => 30 * 60,
        }
    }

    /// How long a tab may be left alone before it closes itself,
    /// in seconds (the Mac's TabLife intervals: 12 hours, a day,
    /// a week, a month). None when tabs never close.
    pub fn tab_life_secs(&self) -> Option<u64> {
        match self.tab_life.as_str() {
            "12h" => Some(12 * 60 * 60),
            "day" => Some(24 * 60 * 60),
            "week" => Some(7 * 24 * 60 * 60),
            "month" => Some(30 * 24 * 60 * 60),
            _ => None,
        }
    }

    /// Whether this host is kept awake from its site card.
    pub fn awake_kept(&self, host: &str) -> bool {
        self.awake_sites.iter().any(|kept| kept == host)
    }

    /// Keep a host awake, or let it sleep again.
    pub fn set_awake(&mut self, host: &str, kept: bool) {
        if kept {
            if !self.awake_kept(host) {
                self.awake_sites.push(host.to_string());
            }
        } else {
            self.awake_sites.retain(|site| site != host);
        }
    }

    /// Remember this host's page size. Actual size forgets, so the
    /// table only holds sites sized away from it.
    pub fn set_zoom(&mut self, host: &str, level: f64) {
        if (level - 1.0).abs() < 0.001 {
            self.zoom.remove(host);
        } else {
            self.zoom.insert(host.to_string(), level);
        }
    }
}

/// The origin a permission belongs to: scheme, host, and a
/// non-default port when the address carries one. `None` for a
/// page with no origin (about:blank and the like).
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split('/').next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() => {
            (host, Some(port.to_string()))
        }
        _ => (authority, None),
    };
    if host.is_empty() {
        return None;
    }
    let host = host.to_lowercase();
    let default_port = if scheme == "https" { "443" } else { "80" };
    match port {
        Some(port) if port != default_port => Some(format!("{scheme}://{host}:{port}")),
        _ => Some(format!("{scheme}://{host}")),
    }
}

/// The host of an http or https address, lower-cased, without a
/// port. `None` when the address has none.
pub fn host_of(url: &str) -> Option<String> {
    let origin = origin_of(url)?;
    let authority = origin.split("://").nth(1)?;
    Some(authority.split(':').next().unwrap_or(authority).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("search-linux-prefs-{name}.json"))
    }

    #[test]
    fn defaults_match_a_fresh_install() {
        let prefs = Prefs::default();
        assert_eq!(prefs.look, Look::System);
        assert_eq!(prefs.engine, Engine::Google);
        assert!(prefs.blocker_enabled);
        assert!(prefs.blocker_paused.is_empty());
        assert!(!prefs.bookmarks_bar);
        assert!(prefs.keywords.is_empty());
        assert_eq!(prefs.search_template(), "https://www.google.com/search?q=%s");
    }

    #[test]
    fn round_trip_keeps_everything() {
        let path = temp("roundtrip");
        let prefs = Prefs {
            look: Look::Dark,
            engine: Engine::Custom,
            custom_engine: "example.com/?q={searchTerms}".into(),
            blocker_enabled: false,
            blocker_paused: vec!["example.com".into()],
            bookmarks_bar: true,
            site_permissions: Default::default(),
            autoplay: Default::default(),
            zoom: Default::default(),
            site_notifications: true,
            captive_portals: true,
            custom_filters_enabled: true,
            my_filters: "||ads.example.com^\n##.sponsored".into(),
            filter_lists: vec!["https://filters.example.com/list.txt".into()],
            filter_attempts: [("https://filters.example.com/list.txt".into(), 1234.5)]
                .into_iter()
                .collect(),
            passwords_offer: true,
            passwords_fill: true,
            password_never: Vec::new(),
            dusk: true,
            dusk_sites: [("example.com".into(), false)].into_iter().collect(),
            awake_sites: vec!["example.com".into()],
            sleeps_tabs: false,
            sleep_pace: "sooner".into(),
            tab_life: "week".into(),
            spaces_on: true,
            downloads_dir: "/home/bassam/Downloads".into(),
            asks_where_to_save: true,
            keywords: vec![crate::keyword::Keyword {
                id: "kw-yt".into(),
                keyword: "yt".into(),
                template: "https://www.youtube.com/results?search_query=%s".into(),
            }],
        };
        prefs.save(&path);
        assert_eq!(Prefs::load(&path), prefs);
        assert_eq!(prefs.search_template(), "https://example.com/?q=%s");
        assert!(prefs.blocker_paused_on("example.com"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn permissions_autoplay_and_zoom_remember() {
        let mut prefs = Prefs::default();
        assert_eq!(prefs.site_permission("https://example.com", "camera"), None);
        prefs.set_site_permission("https://example.com", "camera", Some(true));
        prefs.set_site_permission("https://example.com", "location", Some(false));
        assert_eq!(prefs.site_permission("https://example.com", "camera"), Some(true));
        assert_eq!(prefs.site_permission("https://example.com", "location"), Some(false));
        prefs.set_site_permission("https://example.com", "camera", None);
        assert_eq!(prefs.site_permission("https://example.com", "camera"), None);

        assert!(prefs.autoplay_allowed("example.com"));
        prefs.set_autoplay("example.com", false);
        assert!(!prefs.autoplay_allowed("example.com"));
        assert!(prefs.autoplay_allowed("other.example"));

        assert_eq!(prefs.zoom_for("example.com"), 1.0);
        prefs.set_zoom("example.com", 1.25);
        assert_eq!(prefs.zoom_for("example.com"), 1.25);
        prefs.set_zoom("example.com", 1.0);
        assert_eq!(prefs.zoom_for("example.com"), 1.0);
        assert!(prefs.zoom.is_empty());
    }

    #[test]
    fn tab_life_waits_match_the_mac() {
        let mut prefs = Prefs::default();
        assert_eq!(prefs.tab_life_secs(), None);
        prefs.tab_life = "12h".into();
        assert_eq!(prefs.tab_life_secs(), Some(12 * 60 * 60));
        prefs.tab_life = "day".into();
        assert_eq!(prefs.tab_life_secs(), Some(24 * 60 * 60));
        prefs.tab_life = "week".into();
        assert_eq!(prefs.tab_life_secs(), Some(7 * 24 * 60 * 60));
        prefs.tab_life = "month".into();
        assert_eq!(prefs.tab_life_secs(), Some(30 * 24 * 60 * 60));
        prefs.tab_life = "whenever".into();
        assert_eq!(prefs.tab_life_secs(), None);
    }

    #[test]
    fn sleep_pace_waits_match_the_mac() {
        let mut prefs = Prefs::default();
        assert!(prefs.sleeps_tabs);
        assert_eq!(prefs.sleep_after_secs(), 30 * 60);
        prefs.sleep_pace = "later".into();
        assert_eq!(prefs.sleep_after_secs(), 2 * 60 * 60);
        prefs.sleep_pace = "sooner".into();
        assert_eq!(prefs.sleep_after_secs(), 10 * 60);
        prefs.sleep_pace = "whenever".into();
        assert_eq!(prefs.sleep_after_secs(), 30 * 60);
    }

    #[test]
    fn downloads_folder_falls_back_space_then_settings_then_home() {
        let home = std::path::Path::new("/home/bassam");
        let mut prefs = Prefs::default();
        assert_eq!(prefs.folder_for_download("", home), home.join("Downloads"));
        prefs.downloads_dir = "/tmp/from-settings".into();
        assert_eq!(
            prefs.folder_for_download("", home),
            std::path::PathBuf::from("/tmp/from-settings")
        );
        assert_eq!(
            prefs.folder_for_download("/tmp/from-space", home),
            std::path::PathBuf::from("/tmp/from-space")
        );
    }

    #[test]
    fn origins_carry_only_a_non_default_port() {
        assert_eq!(origin_of("https://example.com/path?q=1").as_deref(), Some("https://example.com"));
        assert_eq!(origin_of("https://user@example.com:8443/").as_deref(), Some("https://example.com:8443"));
        assert_eq!(origin_of("http://EXAMPLE.com:80/").as_deref(), Some("http://example.com"));
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(host_of("https://example.com:8443/x").as_deref(), Some("example.com"));
    }

    #[test]
    fn missing_and_corrupt_files_read_as_defaults() {
        let path = temp("corrupt");
        std::fs::write(&path, b"[]").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        let _ = std::fs::remove_file(path.with_extension("json.broken"));
    }
}
