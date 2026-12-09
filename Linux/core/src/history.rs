//! Port (subset) of `Sources/Search/History.swift`: where you have
//! been, so the field can finish the address for you.
//!
//! Carried over: the URL identity (scheme and host lowercased, user
//! and fragment dropped, an empty path read as the home page),
//! recording visits with a count and a last-seen time, and the recent
//! list. The Swift ranking weights and homepage trails arrive when
//! the address field grows its full suggestion list; ranking here is
//! count times a recency decay, newest first for ties.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ENTRIES: usize = 5000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub key: String,
    #[serde(default)]
    pub title: String,
    pub count: u32,
    /// Seconds since the Unix epoch.
    pub last: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    visits: HashMap<String, Visit>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The stable identity of a URL, as `History.identity` computes it.
/// Non-web addresses keep their string form, matching the Swift
/// fallback for components it cannot parse.
pub fn identity(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let scheme = scheme.to_lowercase();
    let (authority, tail) = match rest.find(['/', '?', '#']) {
        Some(pos) => (&rest[..pos], &rest[pos..]),
        None => (rest, ""),
    };
    // Drop user info; keep host and port.
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    let hostport = hostport.to_lowercase();
    let (path, query) = match tail.find('?') {
        Some(pos) => (&tail[..pos], &tail[pos..]),
        None => (tail, ""),
    };
    let path = path.split('#').next().unwrap_or(path);
    let query = query.split('#').next().unwrap_or(query);
    let path = if path.is_empty() { "/" } else { path };
    format!("{scheme}://{hostport}{path}{query}")
}

pub fn is_web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

impl History {
    pub fn load(path: &Path) -> History {
        let Ok(bytes) = std::fs::read(path) else {
            return History::default();
        };
        serde_json::from_slice::<History>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            History::default()
        })
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    /// Record a visit. About pages and non-web addresses are left out,
    /// as `History.record` leaves them out.
    pub fn record(&mut self, url: &str, title: &str) {
        self.record_at(url, title, now_secs());
    }

    pub fn record_at(&mut self, url: &str, title: &str, at: u64) {
        if !is_web(url) {
            return;
        }
        let key = identity(url);
        if key.is_empty() {
            return;
        }
        let entry = self.visits.entry(key.clone()).or_insert(Visit {
            url: url.to_string(),
            key: key.clone(),
            title: String::new(),
            count: 0,
            last: at,
        });
        entry.count += 1;
        entry.last = at;
        entry.url = url.to_string();
        if !title.is_empty() {
            entry.title = title.to_string();
        }
        if self.visits.len() > MAX_ENTRIES {
            self.prune(at);
        }
    }

    fn prune(&mut self, _at: u64) {
        let mut by_age: Vec<(u64, String)> = self
            .visits
            .values()
            .map(|visit| (visit.last, visit.key.clone()))
            .collect();
        by_age.sort();
        let drop_count = self.visits.len() - MAX_ENTRIES;
        for (_, key) in by_age.into_iter().take(drop_count) {
            self.visits.remove(&key);
        }
    }

    pub fn get(&self, url: &str) -> Option<&Visit> {
        self.visits.get(&identity(url))
    }

    /// Been to this host before, on any page: what DNSRetry asks
    /// before trying a guessed address again.
    pub fn known_host(&self, host: &str) -> bool {
        let host = host.to_lowercase();
        self.visits
            .values()
            .any(|visit| crate::prefs::host_of(&visit.url).as_deref() == Some(host.as_str()))
    }

    /// Every visit, newest first, at most `limit`.
    pub fn all_by_last(&self, limit: usize) -> Vec<Visit> {
        let mut newest: Vec<&Visit> = self.visits.values().collect();
        newest.sort_by(|a, b| b.last.cmp(&a.last).then(b.count.cmp(&a.count)));
        newest.truncate(limit);
        newest.into_iter().cloned().collect()
    }

    /// Forget one place. Returns true when it was known.
    pub fn remove(&mut self, url: &str) -> bool {
        self.visits.remove(&identity(url)).is_some()
    }

    pub fn clear(&mut self) {
        self.visits.clear();
    }

    pub fn len(&self) -> usize {
        self.visits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.visits.is_empty()
    }

    /// The newest places, as the History menu lists them: eight, by
    /// last visit, newest first.
    pub fn recent(&self) -> Vec<Visit> {
        let mut newest: Vec<&Visit> = self.visits.values().collect();
        newest.sort_by(|a, b| b.last.cmp(&a.last).then(b.count.cmp(&a.count)));
        newest.truncate(8);
        newest.into_iter().cloned().collect()
    }

    /// Address suggestions for typed text, best first, at most `limit`.
    /// A visit matches when the needle appears in its address or its
    /// title; ranking is visit count faded by age, counted in days.
    pub fn suggestions(&self, typed: &str, limit: usize) -> Vec<Visit> {
        let needle = typed.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let now = now_secs() as f64;
        let mut scored: Vec<(f64, &Visit)> = self
            .visits
            .values()
            .filter(|visit| {
                visit.url.to_lowercase().contains(&needle)
                    || visit.title.to_lowercase().contains(&needle)
            })
            .map(|visit| {
                let age_days = ((now - visit.last as f64) / 86_400.0).max(0.0);
                let fade = (-age_days / 30.0).exp();
                let prefix = if visit.url.to_lowercase().contains(&needle)
                    && visit
                        .url
                        .to_lowercase()
                        .split("://")
                        .nth(1)
                        .unwrap_or("")
                        .starts_with(&needle)
                {
                    2.0
                } else {
                    1.0
                };
                (visit.count as f64 * fade * prefix, visit)
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(limit);
        scored.into_iter().map(|(_, visit)| visit.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_normalizes_like_swift() {
        assert_eq!(identity("HTTPS://User@Example.COM"), "https://example.com/");
        assert_eq!(
            identity("https://example.com/page#section"),
            "https://example.com/page"
        );
        assert_eq!(
            identity("https://example.com/?q=rust#top"),
            "https://example.com/?q=rust"
        );
        assert_eq!(identity("about:blank"), "about:blank");
    }

    #[test]
    fn record_counts_and_keeps_latest_title() {
        let mut history = History::default();
        history.record_at("https://example.com/a", "First", 1_700_000_000);
        history.record_at("https://EXAMPLE.com/a#x", "", 1_700_000_100);
        history.record_at("https://example.com/a", "Second", 1_700_000_200);
        assert_eq!(history.len(), 1);
        let visit = history.get("https://example.com/a").unwrap();
        assert_eq!(visit.count, 3);
        assert_eq!(visit.title, "Second");
        assert_eq!(visit.last, 1_700_000_200);
    }

    #[test]
    fn non_web_addresses_are_not_recorded() {
        let mut history = History::default();
        history.record_at("about:blank", "", 1);
        history.record_at("file:///tmp/x.html", "Local", 2);
        assert!(history.is_empty());
    }

    #[test]
    fn recent_is_newest_eight_first() {
        let mut history = History::default();
        for i in 0..12u64 {
            history.record_at(&format!("https://site{i}.example/"), "", 1_000 + i);
        }
        let recent = history.recent();
        assert_eq!(recent.len(), 8);
        assert_eq!(recent[0].url, "https://site11.example/");
        assert_eq!(recent[7].url, "https://site4.example/");
    }

    #[test]
    fn remove_and_clear_forget_places() {
        let mut history = History::default();
        history.record_at("https://example.com/a", "A", 10);
        history.record_at("https://example.com/b", "B", 20);
        assert!(history.remove("https://EXAMPLE.com/a#frag"));
        assert!(!history.remove("https://example.com/a"));
        assert_eq!(history.len(), 1);
        assert_eq!(history.all_by_last(10).len(), 1);
        history.clear();
        assert!(history.is_empty());
    }

    #[test]
    fn suggestions_rank_and_match() {
        let mut history = History::default();
        history.record_at("https://www.rust-lang.org/", "Rust", 2_000_000_000);
        history.record_at("https://www.rust-lang.org/", "Rust", 2_000_000_100);
        history.record_at("https://example.com/rust-tips", "Tips", 2_000_000_200);
        let found = history.suggestions("rust", 5);
        assert_eq!(found.len(), 2);
        assert!(found[0].url.contains("rust-lang"));
        assert!(history.suggestions("", 5).is_empty());
        assert!(history.suggestions("cobol", 5).is_empty());
    }
}
