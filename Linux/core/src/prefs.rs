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
        self.blocker_paused.iter().any(|paused| paused == host)
    }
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
        };
        prefs.save(&path);
        assert_eq!(Prefs::load(&path), prefs);
        assert_eq!(prefs.search_template(), "https://example.com/?q=%s");
        assert!(prefs.blocker_paused_on("example.com"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_and_corrupt_files_read_as_defaults() {
        let path = temp("corrupt");
        std::fs::write(&path, b"[]").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        let _ = std::fs::remove_file(path.with_extension("json.broken"));
    }
}
