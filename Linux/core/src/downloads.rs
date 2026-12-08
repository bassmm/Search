//! The downloads list: what came down, where it landed, and whether
//! it finished. Kept as one JSON file beside the session, newest
//! first, capped so a busy month of downloads stays a small file.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_RECORDS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadState {
    InProgress,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: u64,
    pub url: String,
    pub filename: String,
    /// Local path the file landed at, empty until known.
    #[serde(default)]
    pub path: String,
    pub state: DownloadState,
    /// Why a download failed, when it did.
    #[serde(default)]
    pub error: String,
    /// Seconds since the Unix epoch when it started.
    pub started: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub records: Vec<Record>,
    #[serde(default)]
    next_id: u64,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Store {
    pub fn load(path: &Path) -> Store {
        let Ok(bytes) = std::fs::read(path) else {
            return Store::default();
        };
        serde_json::from_slice::<Store>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Store::default()
        })
    }

    /// Whether anything is still arriving.
    pub fn any_in_progress(&self) -> bool {
        self.records.iter().any(|record| record.state == DownloadState::InProgress)
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    /// Start recording a download. Returns its id, for the finish
    /// and fail calls that follow.
    pub fn add(&mut self, url: &str, filename: &str, path: &str) -> u64 {
        self.add_at(url, filename, path, now_secs())
    }

    pub fn add_at(&mut self, url: &str, filename: &str, path: &str, started: u64) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.records.insert(
            0,
            Record {
                id,
                url: url.to_string(),
                filename: filename.to_string(),
                path: path.to_string(),
                state: DownloadState::InProgress,
                error: String::new(),
                started,
            },
        );
        self.records.truncate(MAX_RECORDS);
        id
    }

    pub fn finish(&mut self, id: u64) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.state = DownloadState::Done;
        }
    }

    pub fn fail(&mut self, id: u64, error: &str) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.state = DownloadState::Failed;
            record.error = error.to_string();
        }
    }

    pub fn cancel(&mut self, id: u64) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.state = DownloadState::Cancelled;
        }
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.records.len();
        self.records.retain(|r| r.id != id);
        self.records.len() != before
    }

    /// Forget everything that is not still arriving.
    pub fn clear_finished(&mut self) {
        self.records
            .retain(|r| r.state == DownloadState::InProgress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_add_finish_fail_remove() {
        let mut store = Store::default();
        let first = store.add_at("https://example.com/a.zip", "a.zip", "/tmp/a.zip", 100);
        let second = store.add_at("https://example.com/b.pdf", "b.pdf", "/tmp/b.pdf", 200);
        assert_eq!(store.records.len(), 2);
        assert_eq!(store.records[0].id, second);
        store.finish(first);
        store.fail(second, "connection lost");
        assert_eq!(store.records[0].state, DownloadState::Failed);
        assert_eq!(store.records[0].error, "connection lost");
        assert_eq!(store.records[1].state, DownloadState::Done);
        assert!(store.remove(first));
        assert!(!store.remove(first));
        assert_eq!(store.records.len(), 1);
    }

    #[test]
    fn clear_finished_keeps_only_arrivals() {
        let mut store = Store::default();
        let done = store.add_at("https://example.com/a", "a", "/tmp/a", 1);
        let _arriving = store.add_at("https://example.com/b", "b", "/tmp/b", 2);
        store.finish(done);
        store.clear_finished();
        assert_eq!(store.records.len(), 1);
        assert_eq!(store.records[0].state, DownloadState::InProgress);
    }

    #[test]
    fn records_cap_at_the_maximum() {
        let mut store = Store::default();
        for i in 0..(MAX_RECORDS + 10) {
            store.add_at("https://example.com/x", "x", "/tmp/x", i as u64);
        }
        assert_eq!(store.records.len(), MAX_RECORDS);
    }

    #[test]
    fn round_trip_through_json() {
        let path = std::env::temp_dir().join("search-linux-downloads-roundtrip.json");
        let mut store = Store::default();
        let id = store.add_at("https://example.com/a.zip", "a.zip", "/tmp/a.zip", 42);
        store.finish(id);
        store.save(&path);
        let loaded = Store::load(&path);
        assert_eq!(loaded.records, store.records);
        let _ = std::fs::remove_file(&path);
    }
}
