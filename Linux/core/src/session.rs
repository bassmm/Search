//! Port (subset) of `Sources/Search/Session.swift`: what was open last
//! time. A list of addresses and their names, and which one was in
//! front. Pins, groups, and splits join when those features do.
//!
//! Two rules carry over from the Swift: a missing file reads as an
//! empty session, and a file that is there but will not decode is
//! quarantined instead of silently overwritten, because overwriting
//! it without a trace is how yesterday's tabs disappear.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    pub tabs: Vec<Entry>,
    pub active: usize,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            tabs: Vec::new(),
            active: 0,
        }
    }
}

impl Shape {
    /// Clamp `active` to a valid tab, the way a restore must when the
    /// file and the window disagree.
    pub fn restored_active(&self) -> Option<usize> {
        if self.tabs.is_empty() {
            None
        } else {
            Some(self.active.min(self.tabs.len() - 1))
        }
    }
}

pub fn read(path: &Path) -> Shape {
    let Ok(bytes) = std::fs::read(path) else {
        return Shape::default();
    };
    match serde_json::from_slice::<Shape>(&bytes) {
        Ok(shape) => shape,
        Err(_) => {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Shape::default()
        }
    }
}

pub fn write(path: &Path, shape: &Shape) {
    let Ok(bytes) = serde_json::to_vec_pretty(shape) else {
        return;
    };
    let _ = crate::paths::write_atomic(path, &bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("search-linux-session-{name}.json"))
    }

    use std::path::PathBuf;

    #[test]
    fn missing_file_is_an_empty_session() {
        let path = temp("missing");
        let _ = std::fs::remove_file(&path);
        assert_eq!(read(&path), Shape::default());
    }

    #[test]
    fn round_trip_keeps_tabs_and_active() {
        let path = temp("roundtrip");
        let shape = Shape {
            tabs: vec![
                Entry {
                    url: "https://example.com/".into(),
                    title: "Example".into(),
                },
                Entry {
                    url: "https://www.rust-lang.org/".into(),
                    title: String::new(),
                },
            ],
            active: 1,
        };
        write(&path, &shape);
        assert_eq!(read(&path), shape);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_file_is_quarantined_not_overwritten() {
        let path = temp("corrupt");
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(read(&path), Shape::default());
        let quarantine = path.with_extension("json.broken");
        assert!(quarantine.exists());
        assert!(!path.exists());
        let _ = std::fs::remove_file(&quarantine);
    }

    #[test]
    fn active_clamps_into_range() {
        let shape = Shape {
            tabs: vec![Entry {
                url: "https://example.com/".into(),
                title: String::new(),
            }],
            active: 9,
        };
        assert_eq!(shape.restored_active(), Some(0));
        assert_eq!(Shape::default().restored_active(), None);
    }
}
