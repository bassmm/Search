//! Taking things off a page and keeping them off. Port of the store
//!half of `Sources/Search/Curtain.swift`: what was hidden, by site,
//! as a list of selectors, and the stylesheet that puts them back
//! on every visit. The picker page script is extracted from the
//! Swift source by `scripts/extract-js.py`, like the reader's.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SHEETS_JS: &str = include_str!("../js/veil-sheets.js");
pub const PICKER_JS: &str = include_str!("../js/veil-picker.js");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Veil {
    pub selector: String,
    /// What it was, in words, so the hidden list reads like something
    /// rather than like a stylesheet.
    #[serde(default)]
    pub label: String,
    /// How big it was and where it sat, from when it was hidden.
    #[serde(default)]
    pub note: String,
    /// Seconds since the Unix epoch.
    #[serde(default)]
    pub date: u64,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Curtain {
    #[serde(default)]
    pub by_host: HashMap<String, Vec<Veil>>,
}

impl Curtain {
    pub fn load(path: &Path) -> Curtain {
        let Ok(bytes) = std::fs::read(path) else {
            return Curtain::default();
        };
        serde_json::from_slice::<Curtain>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Curtain::default()
        })
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    /// The host a site's rules are kept under: lowercased, with any
    /// leading `www.` dropped, as the Mac store keys them.
    pub fn host_of(url: &str) -> Option<String> {
        let rest = url.split("://").nth(1)?;
        let authority = rest.split(['/', '?', '#']).next()?;
        let host = authority.rsplit('@').next()?;
        let host = host.split(':').next()?.to_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
        if host.is_empty() {
            None
        } else {
            Some(host)
        }
    }

    pub fn veils(&self, host: Option<&str>) -> &[Veil] {
        const EMPTY: &[Veil] = &[];
        match host.and_then(|host| self.by_host.get(host)) {
            Some(list) => list,
            None => EMPTY,
        }
    }

    /// Hide one thing on a site. A selector already hidden there is
    /// left alone. Returns true when it was newly hidden.
    pub fn hide(&mut self, selector: &str, label: &str, note: &str, host: &str) -> bool {
        self.hide_at(selector, label, note, host, now_secs())
    }

    pub fn hide_at(
        &mut self,
        selector: &str,
        label: &str,
        note: &str,
        host: &str,
        date: u64,
    ) -> bool {
        let list = self.by_host.entry(host.to_string()).or_default();
        if list.iter().any(|veil| veil.selector == selector) {
            return false;
        }
        list.push(Veil {
            selector: selector.to_string(),
            label: label.to_string(),
            note: note.to_string(),
            date,
        });
        true
    }

    /// Put one thing back.
    pub fn restore(&mut self, selector: &str, host: &str) {
        if let Some(list) = self.by_host.get_mut(host) {
            list.retain(|veil| veil.selector != selector);
        }
        if self.by_host.get(host).map(|list| list.is_empty()) == Some(true) {
            self.by_host.remove(host);
        }
    }

    /// Put the last hidden thing on a site back.
    pub fn undo(&mut self, host: &str) -> Option<Veil> {
        let list = self.by_host.get_mut(host)?;
        let popped = list.pop();
        if list.is_empty() {
            self.by_host.remove(host);
        }
        popped
    }

    pub fn restore_all(&mut self, host: &str) {
        self.by_host.remove(host);
    }

    /// The stylesheet for a site. Each selector stands alone in its
    /// own rule, so one the browser cannot parse takes down only
    /// itself. `without` leaves one selector out, which is how a
    /// preview shows what bringing it back would look like.
    pub fn css(&self, host: Option<&str>, without: Option<&str>) -> String {
        self.veils(host)
            .iter()
            .filter(|veil| without != Some(veil.selector.as_str()))
            .map(|veil| rule(&veil.selector))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// One thing taken off. Three ids no element has lift the rule above
/// any `!important` a page is likely to write, exactly as the Mac
/// rule does; `:is()` keeps the picked selector whole.
pub fn rule(selector: &str) -> String {
    format!(
        ":is({selector}):not(#office-veiled):not(#office-veiled):not(#office-veiled) \
         {{ display: none !important; }}"
    )
}

/// The script that puts a veil stylesheet in place of the page's own
/// drawing, through an adopted stylesheet where CSP allows it. The
/// CSS is escaped for its template literal, as `Veiling.style` does.
pub fn style_script(css: &str) -> String {
    let escaped = css
        .replace('\\', "\\\\")
        .replace('`', "\\`")
        .replace('$', "\\$");
    format!(
        "(function () {{\n{SHEETS_JS}\nwindow.__officeSheet('office-veil', `{escaped}`);\n}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_of_matches_the_mac_keys() {
        assert_eq!(
            Curtain::host_of("https://WWW.Example.COM/page"),
            Some("example.com".into())
        );
        assert_eq!(
            Curtain::host_of("https://user@example.com:8443/x"),
            Some("example.com".into())
        );
        assert_eq!(Curtain::host_of("about:blank"), None);
    }

    #[test]
    fn hide_dedups_and_undo_pops_last() {
        let mut curtain = Curtain::default();
        assert!(curtain.hide_at(".banner", "Banner", "300×80 · top centre", "example.com", 10));
        assert!(!curtain.hide_at(".banner", "Banner", "", "example.com", 11));
        assert!(curtain.hide_at("#paywall", "Paywall", "", "example.com", 12));
        assert_eq!(curtain.veils(Some("example.com")).len(), 2);
        let undone = curtain.undo("example.com").unwrap();
        assert_eq!(undone.selector, "#paywall");
        assert_eq!(curtain.veils(Some("example.com")).len(), 1);
        assert!(curtain.undo("other.example").is_none());
    }

    #[test]
    fn restore_prunes_empty_hosts() {
        let mut curtain = Curtain::default();
        curtain.hide_at(".banner", "Banner", "", "example.com", 10);
        curtain.restore(".banner", "example.com");
        assert!(curtain.by_host.is_empty());
        curtain.hide_at(".banner", "Banner", "", "example.com", 10);
        curtain.restore_all("example.com");
        assert!(curtain.by_host.is_empty());
    }

    #[test]
    fn css_rules_match_the_mac_shape() {
        assert_eq!(
            rule(".banner"),
            ":is(.banner):not(#office-veiled):not(#office-veiled):not(#office-veiled) \
             { display: none !important; }"
        );
        let mut curtain = Curtain::default();
        curtain.hide_at(".banner", "Banner", "", "example.com", 10);
        curtain.hide_at("#paywall", "Paywall", "", "example.com", 11);
        let css = curtain.css(Some("example.com"), None);
        assert_eq!(css.lines().count(), 2);
        let spared = curtain.css(Some("example.com"), Some(".banner"));
        assert!(!spared.contains(".banner"));
        assert!(spared.contains("#paywall"));
        assert_eq!(curtain.css(Some("elsewhere.example"), None), "");
    }

    #[test]
    fn style_script_escapes_for_its_template_literal() {
        let script = style_script(".a\\b `c` $d { display: none }");
        assert!(script.contains("office-veil"));
        assert!(script.contains(".a\\\\b"));
        assert!(script.contains("\\`c\\`"));
        assert!(script.contains("\\$d"));
        assert!(script.contains("__officeSheet"));
    }

    #[test]
    fn picker_script_carries_the_mac_picker() {
        assert!(PICKER_JS.contains("__officeVeil"));
        assert!(PICKER_JS.contains("officeVeil"));
        assert!(SHEETS_JS.contains("__officeSheet"));
    }

    #[test]
    fn round_trip_through_json() {
        let path = std::env::temp_dir().join("search-linux-hidden-roundtrip.json");
        let mut curtain = Curtain::default();
        curtain.hide_at(".banner", "Banner", "note", "example.com", 42);
        curtain.save(&path);
        let loaded = Curtain::load(&path);
        assert_eq!(loaded.by_host, curtain.by_host);
        let _ = std::fs::remove_file(&path);
    }
}
