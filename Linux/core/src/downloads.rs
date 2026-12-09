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
    Paused,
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
    /// Bytes in so far, and the expected total (0 until known).
    #[serde(default)]
    pub received: u64,
    #[serde(default)]
    pub total: u64,
    /// Ours to pause and resume (the streaming engine), as
    /// opposed to WebKit's own downloads, which can only cancel.
    #[serde(default)]
    pub resumable: bool,
}

impl Record {
    /// How far along, when the size is known.
    pub fn fraction(&self) -> Option<f64> {
        if self.total > 0 {
            Some((self.received as f64 / self.total as f64).clamp(0.0, 1.0))
        } else {
            None
        }
    }

    /// What the row says about the amount so far
    /// (`FetchRow.bytes` on the Mac).
    pub fn amount(&self) -> String {
        let received = format_bytes(self.received);
        if self.total > 0 {
            format!("{received} of {}", format_bytes(self.total))
        } else {
            format!("{received} downloaded")
        }
    }
}

/// A byte count as the Mac's file formatter says it ("4.2 MB").
pub fn format_bytes(count: u64) -> String {
    const UNITS: [&str; 6] = ["bytes", "KB", "MB", "GB", "TB", "PB"];
    if count < 1000 {
        return if count == 1 {
            "1 byte".to_string()
        } else {
            format!("{count} bytes")
        };
    }
    let mut value = count as f64;
    let mut unit = 0usize;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let text = format!("{value:.1}");
    let text = text.strip_suffix(".0").unwrap_or(&text);
    format!("{text} {}", UNITS[unit])
}

/// The name a download is saved under: only the last part of
/// what the page suggested, never a path out of the folder
/// (`Browser.fileName` on the Mac).
pub fn file_name(suggested: &str) -> String {
    let last = suggested.rsplit('/').next().unwrap_or(suggested);
    match last {
        "" | "." | ".." => "download".to_string(),
        other => other.to_string(),
    }
}

/// A path in `folder` that nothing wears yet: WebKit refuses
/// to write over a file, so a taken name gains a number
/// ("report 2.pdf") (`Browser.free` on the Mac).
pub fn free_path(folder: &Path, name: &str) -> std::path::PathBuf {
    let candidate = folder.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());
    let ext = path
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    let mut n = 2u64;
    loop {
        let candidate = folder.join(format!("{stem} {n}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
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
                received: 0,
                total: 0,
                resumable: false,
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

    /// Forget everything that is not still arriving or held
    /// for resuming.
    pub fn clear_finished(&mut self) {
        self.records.retain(|r| {
            r.state == DownloadState::InProgress || r.state == DownloadState::Paused
        });
    }

    pub fn get(&self, id: u64) -> Option<&Record> {
        self.records.iter().find(|r| r.id == id)
    }

    /// Bytes in and the expected total (0 keeps the total).
    pub fn set_progress(&mut self, id: u64, received: u64, total: u64) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.received = received;
            if total > 0 {
                record.total = total;
            }
        }
    }

    pub fn set_state(&mut self, id: u64, state: DownloadState) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.state = state;
        }
    }

    pub fn set_resumable(&mut self, id: u64, resumable: bool) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.resumable = resumable;
        }
    }

    /// A download is going again from the beginning (Retry):
    /// counts reset, the error let go.
    pub fn restart(&mut self, id: u64) {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.state = DownloadState::InProgress;
            record.received = 0;
            record.total = 0;
            record.error = String::new();
        }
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
    fn bytes_format_like_the_mac_file_formatter() {
        assert_eq!(format_bytes(0), "0 bytes");
        assert_eq!(format_bytes(1), "1 byte");
        assert_eq!(format_bytes(512), "512 bytes");
        assert_eq!(format_bytes(1500), "1.5 KB");
        assert_eq!(format_bytes(10_000_000), "10 MB");
        assert_eq!(format_bytes(4_200_000), "4.2 MB");
        assert_eq!(format_bytes(2_500_000_000), "2.5 GB");
    }

    #[test]
    fn progress_and_amount_read_like_the_row() {
        let mut store = Store::default();
        let id = store.add_at("https://example.com/a.zip", "a.zip", "/tmp/a.zip", 1);
        store.set_progress(id, 4200, 10_000);
        let record = store.get(id).expect("the record");
        assert_eq!(record.amount(), "4.2 KB of 10 KB");
        assert_eq!(record.fraction(), Some(0.42));
        let unknown = store.add_at("https://example.com/b", "b", "/tmp/b", 2);
        store.set_progress(unknown, 512, 0);
        assert_eq!(store.get(unknown).expect("the record").amount(), "512 bytes downloaded");
        assert_eq!(store.get(unknown).expect("the record").fraction(), None);
        store.set_state(id, DownloadState::Paused);
        store.restart(id);
        let record = store.get(id).expect("the record");
        assert_eq!(record.state, DownloadState::InProgress);
        assert_eq!(record.received, 0);
    }

    #[test]
    fn a_suggested_name_is_only_its_last_part() {
        assert_eq!(file_name("report.pdf"), "report.pdf");
        assert_eq!(file_name("../../etc/passwd"), "passwd");
        assert_eq!(file_name("a/b/"), "download");
        assert_eq!(file_name(""), "download");
        assert_eq!(file_name(".."), "download");
    }

    #[test]
    fn a_taken_name_gains_a_number() {
        let folder = std::env::temp_dir().join("search-linux-free-path");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free_path(&folder, "report.pdf"), folder.join("report.pdf"));
        std::fs::write(folder.join("report.pdf"), b"").unwrap();
        assert_eq!(free_path(&folder, "report.pdf"), folder.join("report 2.pdf"));
        std::fs::write(folder.join("report 2.pdf"), b"").unwrap();
        assert_eq!(free_path(&folder, "report.pdf"), folder.join("report 3.pdf"));
        std::fs::write(folder.join("notes"), b"").unwrap();
        assert_eq!(free_path(&folder, "notes"), folder.join("notes 2"));
        std::fs::write(folder.join("archive.tar.gz"), b"").unwrap();
        assert_eq!(free_path(&folder, "archive.tar.gz"), folder.join("archive.tar 2.gz"));
        let _ = std::fs::remove_dir_all(&folder);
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
