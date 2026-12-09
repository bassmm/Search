//! The archive: the tabs Search closed by itself, as Arc's
//! archive keeps them (port of `Archive.swift`, minus profiles:
//! Linux keeps one list). Kept thirty days or the last five
//! hundred, newest first; a page already here moves to the top.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Kept at most: far more than anybody scrolls back through,
/// and a small file.
pub const CAP: usize = 500;
/// Kept for a month: past that, History has it.
pub const LASTS_SECS: u64 = 30 * 86_400;

/// One tab Search closed, as the archive keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archived {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// When it was closed, seconds since the epoch.
    pub closed: u64,
}

impl Archived {
    /// What the row shows as its title: the page's, or the site's
    /// when it never got one.
    pub fn label(&self) -> String {
        if self.title.is_empty() {
            let site = self.site();
            if site.is_empty() {
                self.url.clone()
            } else {
                site
            }
        } else {
            self.title.clone()
        }
    }

    /// The host as the Mac keeps it: lower-cased, without its www.
    pub fn site(&self) -> String {
        bare_host(&self.url)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Archive {
    #[serde(default)]
    pub tabs: Vec<Archived>,
    #[serde(default)]
    next_id: u64,
}

impl Archive {
    pub fn load(path: &Path) -> Archive {
        let Ok(bytes) = std::fs::read(path) else {
            return Archive::default();
        };
        serde_json::from_slice::<Archive>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Archive::default()
        })
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    /// A tab Search just closed. A page already here moves to the
    /// top. Only web pages are kept.
    pub fn add(&mut self, url: &str, title: &str, now: u64) {
        if !is_kept(url) {
            return;
        }
        self.tabs.retain(|tab| tab.url != url);
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.insert(
            0,
            Archived {
                id,
                url: url.to_string(),
                title: title.to_string(),
                closed: now,
            },
        );
        self.tabs = trimmed(&self.tabs, now);
    }

    pub fn remove(&mut self, id: u64) {
        self.tabs.retain(|tab| tab.id != id);
    }

    pub fn clear(&mut self) {
        self.tabs.clear();
    }

    /// Removes archived tabs closed at or after `cutoff` (or all
    /// when None), matching granular Clear History.
    pub fn clear_since(&mut self, cutoff: Option<u64>) {
        match cutoff {
            None => self.clear(),
            Some(cutoff) => self.tabs.retain(|tab| tab.closed < cutoff),
        }
    }

    /// What the list shows: past the month, nothing, even before
    /// anything is next added; and, with words typed, what has
    /// all of them in its title or address.
    pub fn listed(&self, matching: &str, now: u64) -> Vec<Archived> {
        let words: Vec<String> = matching
            .to_lowercase()
            .split_whitespace()
            .map(|word| word.to_string())
            .collect();
        trimmed(&self.tabs, now)
            .into_iter()
            .filter(|tab| {
                let text = format!("{} {}", tab.title, tab.url).to_lowercase();
                words.iter().all(|word| text.contains(word.as_str()))
            })
            .collect()
    }
}

/// Newest first, a month at most, and no more than the cap.
pub fn trimmed(list: &[Archived], now: u64) -> Vec<Archived> {
    let since = now.saturating_sub(LASTS_SECS);
    let mut kept: Vec<Archived> = list
        .iter()
        .filter(|tab| tab.closed >= since)
        .cloned()
        .collect();
    kept.sort_by(|a, b| b.closed.cmp(&a.closed));
    kept.truncate(CAP);
    kept
}

/// Only a page worth reopening: a web address within it.
fn is_kept(url: &str) -> bool {
    (url.starts_with("http://") && url.len() > 7)
        || (url.starts_with("https://") && url.len() > 8)
        || (url.starts_with("file://") && url.len() > 7)
}

/// The host, lower-cased and without its www.
fn bare_host(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return String::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    let host = hostport.split(':').next().unwrap_or("");
    let lowered = host.to_lowercase();
    lowered.strip_prefix("www.").unwrap_or(&lowered).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_page_moves_it_to_the_top() {
        let mut archive = Archive::default();
        archive.add("https://example.com/a", "A", 100);
        archive.add("https://example.com/b", "B", 200);
        archive.add("https://example.com/a", "A again", 300);
        assert_eq!(archive.tabs.len(), 2);
        assert_eq!(archive.tabs[0].url, "https://example.com/a");
        assert_eq!(archive.tabs[0].title, "A again");
        assert_eq!(archive.tabs[0].closed, 300);
        assert_ne!(archive.tabs[0].id, archive.tabs[1].id);
    }

    #[test]
    fn only_web_pages_are_kept() {
        let mut archive = Archive::default();
        archive.add("about:blank", "", 100);
        archive.add("data:text/html,x", "", 100);
        archive.add("https://", "", 100);
        archive.add("file:///tmp/x.html", "X", 100);
        assert_eq!(archive.tabs.len(), 1);
        assert_eq!(archive.tabs[0].url, "file:///tmp/x.html");
    }

    #[test]
    fn the_month_and_the_cap_trim() {
        let now = 100 * LASTS_SECS;
        let mut archive = Archive::default();
        archive.add("https://example.com/old", "Old", now - LASTS_SECS - 1);
        archive.add("https://example.com/edge", "Edge", now - LASTS_SECS);
        let listed = archive.listed("", now);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].url, "https://example.com/edge");
        for i in 0..(CAP + 5) {
            archive.add(&format!("https://example.com/{i}"), "T", now);
        }
        assert_eq!(archive.tabs.len(), CAP);
        assert_eq!(archive.tabs[0].url, format!("https://example.com/{}", CAP + 4));
    }

    #[test]
    fn listed_matches_every_word() {
        let now = 10_000;
        let mut archive = Archive::default();
        archive.add("https://example.com/rust-lang", "The Rust Book", now);
        archive.add("https://example.com/cooking", "Pasta", now);
        let hits = archive.listed("rust lang", now);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "The Rust Book");
        assert_eq!(archive.listed("", now).len(), 2);
        assert!(archive.listed("rust pasta", now).is_empty());
        // Past the month, nothing lists.
        assert!(archive.listed("", now + LASTS_SECS + 1).is_empty());
    }

    #[test]
    fn remove_and_clear_since() {
        let mut archive = Archive::default();
        archive.add("https://example.com/a", "A", 100);
        archive.add("https://example.com/b", "B", 200);
        let b = archive.tabs[0].id;
        archive.remove(b);
        assert_eq!(archive.tabs.len(), 1);
        archive.add("https://example.com/c", "C", 300);
        archive.clear_since(Some(250));
        assert_eq!(archive.tabs.len(), 1);
        assert_eq!(archive.tabs[0].url, "https://example.com/a");
        archive.clear_since(None);
        assert!(archive.tabs.is_empty());
    }

    #[test]
    fn labels_read_like_the_mac_rows() {
        let mut archive = Archive::default();
        archive.add("https://www.Example.COM/path", "", 100);
        assert_eq!(archive.tabs[0].label(), "example.com");
        assert_eq!(archive.tabs[0].site(), "example.com");
        archive.add("https://www.ex.com/a", "Named", 200);
        assert_eq!(archive.tabs[0].label(), "Named");
    }

    #[test]
    fn round_trip_through_json() {
        let path = std::env::temp_dir().join("search-linux-archive-roundtrip.json");
        let mut archive = Archive::default();
        archive.add("https://example.com/a", "A", 42);
        archive.save(&path);
        let loaded = Archive::load(&path);
        assert_eq!(loaded.tabs, archive.tabs);
        let _ = std::fs::remove_file(&path);
    }
}
