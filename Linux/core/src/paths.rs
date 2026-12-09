//! Where Search on Linux keeps its files.
//!
//! Follows the XDG basedir rules the Mac app follows in spirit: one
//! data folder for everything the browser writes itself. The
//! `SEARCH_LINUX_DATA_DIR` override exists so tests and screenshot runs
//! never touch the real session.

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SEARCH_LINUX_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("search-linux");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local").join("share").join("search-linux")
}

pub fn session_file() -> PathBuf {
    data_dir().join("session.json")
}

pub fn history_file() -> PathBuf {
    data_dir().join("history.json")
}

pub fn bookmarks_file() -> PathBuf {
    data_dir().join("bookmarks.json")
}

pub fn prefs_file() -> PathBuf {
    data_dir().join("prefs.json")
}

pub fn downloads_file() -> PathBuf {
    data_dir().join("downloads.json")
}

pub fn archive_file() -> PathBuf {
    data_dir().join("archive.json")
}

pub fn hidden_file() -> PathBuf {
    data_dir().join("hidden.json")
}

pub fn filters_dir() -> PathBuf {
    data_dir().join("content-filters")
}

/// Write `contents` to `path` through a neighbouring temporary file, so
/// a quit mid-write never leaves a torn file behind.
pub fn write_atomic(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}
