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

/// The first space: the session and store there were before
/// spaces, as on the Mac. Entries from before spaces carry no
/// space and belong to it.
pub const FIRST_SPACE_ID: &str = "00000000-0000-0000-0000-000000000001";

/// One space: a named set of tabs with site data of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpaceDef {
    pub id: String,
    pub name: String,
    /// Which of the space colours its chrome wears (see
    /// `design::SPACE_COLOURS`). 0 is none, as every space from
    /// before colours reads.
    #[serde(default)]
    pub colour: i32,
    /// This space's downloads folder, when set; empty uses the
    /// folder in Settings, as on the Mac.
    #[serde(default)]
    pub downloads: String,
    /// How strongly the colour washes: "subtle", "rich", or
    /// "vivid". Empty (and anything unrecognised) is Subtle.
    #[serde(default)]
    pub strength: String,
    /// The space's gradient, when it has one: kept beside
    /// its colour, as on the Mac, and written only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::design::SpaceGradient>,
}

impl SpaceDef {
    pub fn personal() -> SpaceDef {
        SpaceDef {
            id: FIRST_SPACE_ID.to_string(),
            name: "Personal".to_string(),
            colour: 0,
            downloads: String::new(),
            strength: String::new(),
            gradient: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// Pinned tabs live at the head of the row, as on the Mac.
    #[serde(default)]
    pub pinned: bool,
    /// A name given to the tab itself, shown instead of the
    /// page's title, as on the Mac.
    #[serde(default)]
    pub name: String,
    /// The partner page's address when the tab is split, empty
    /// when it is not.
    #[serde(default)]
    pub split_url: String,
    /// Which space this tab belongs to. Empty (from before
    /// spaces) reads as the first space.
    #[serde(default)]
    pub space: String,
    /// When the tab was last looked at, seconds since the epoch
    /// (Session.Entry.touched on the Mac). 0 until known. The
    /// closing clock counts from it across quits.
    #[serde(default)]
    pub touched: u64,
    /// When the tab was last let go of (unpinned, or its name
    /// taken away), epoch seconds; 0 when never. The later of
    /// the two starts the closing clock.
    #[serde(default)]
    pub let_go: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub tabs: Vec<Entry>,
    pub active: usize,
    /// Tabs closed most recently first, for reopening with
    /// Ctrl+Shift+T. Kept inside the session file so the list
    /// survives a restart, as it does on the Mac.
    #[serde(default)]
    pub recently_closed: Vec<Entry>,
    /// The spaces, in order. Empty (from before spaces) reads
    /// as the one Personal space.
    #[serde(default)]
    pub spaces: Vec<SpaceDef>,
    /// The space on screen when the session was saved. Empty
    /// reads as the first space.
    #[serde(default)]
    pub active_space: String,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            tabs: Vec::new(),
            active: 0,
            recently_closed: Vec::new(),
            spaces: Vec::new(),
            active_space: String::new(),
        }
    }
}

/// The space an entry belongs to: its own, or the first space
/// when it carries none (from before spaces).
pub fn space_of(entry: &Entry) -> String {
    if entry.space.is_empty() {
        FIRST_SPACE_ID.to_string()
    } else {
        entry.space.clone()
    }
}

/// How many closed tabs reopening remembers.
pub const RECENTLY_CLOSED_CAP: usize = 10;

impl Shape {
    /// Pinned entries first, keeping each group's own order, the
    /// way the row draws them. A saved file already reads this way;
    /// this keeps a hand-edited one honest too.
    pub fn ordered(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = self.tabs.iter().filter(|tab| tab.pinned).cloned().collect();
        out.extend(self.tabs.iter().filter(|tab| !tab.pinned).cloned());
        out
    }

    /// The spaces as they should be read: the saved list, or the
    /// one Personal space from before spaces existed.
    pub fn spaces_or_default(&self) -> Vec<SpaceDef> {
        if self.spaces.is_empty() {
            vec![SpaceDef::personal()]
        } else {
            self.spaces.clone()
        }
    }

    /// One space's entries, pins first in their own order, the
    /// way that space's row draws them.
    pub fn ordered_in(&self, space_id: &str) -> Vec<Entry> {
        let in_space: Vec<&Entry> = self
            .tabs
            .iter()
            .filter(|tab| space_of(tab) == space_id)
            .collect();
        let mut out: Vec<Entry> = in_space.iter().filter(|tab| tab.pinned).map(|tab| (*tab).clone()).collect();
        out.extend(in_space.iter().filter(|tab| !tab.pinned).map(|tab| (*tab).clone()));
        out
    }
}

impl Shape {
    /// Remember a closed tab at the front of the reopening list,
    /// dropping the oldest beyond the cap.
    pub fn push_recent(&mut self, entry: Entry) {
        self.recently_closed.insert(0, entry);
        self.recently_closed.truncate(RECENTLY_CLOSED_CAP);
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
                    name: "Start page".into(),
                    split_url: "https://www.rust-lang.org/".into(),
                    space: String::new(),
                    pinned: false,
                    touched: 0,
                    let_go: 0,
                },
                Entry {
                    url: "https://www.rust-lang.org/".into(),
                    title: String::new(),
                    pinned: true,
                    name: String::new(),
                    split_url: String::new(),
                    space: String::new(),
                    touched: 0,
                    let_go: 0,
                },
            ],
            active: 1,
            recently_closed: vec![Entry {
                url: "https://closed.example/".into(),
                title: "Closed".into(),
                pinned: false,
                name: String::new(),
                split_url: String::new(),
                space: String::new(),
                touched: 0,
                let_go: 0,
            }],
            spaces: vec![
                SpaceDef::personal(),
                SpaceDef {
                    id: "work".into(),
                    name: "Work".into(),
                    colour: 1,
                    downloads: "/home/bassam/Downloads/Work".into(),
                    strength: "rich".into(),
                    gradient: None,
                },
            ],
            active_space: "work".into(),
        };
        write(&path, &shape);
        assert_eq!(read(&path), shape);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn gradient_round_trips_beside_the_colour_and_is_omitted_when_absent() {
        use crate::design::SpaceGradient;
        let gradient = SpaceGradient {
            colours: vec!["#4285F5".into(), "#F59E33".into(), "#9E66E6".into()],
            angle: 45.0,
            grain: true,
        };
        let shape = Shape {
            tabs: Vec::new(),
            active: 0,
            recently_closed: Vec::new(),
            spaces: vec![SpaceDef {
                id: "studio".into(),
                name: "Studio".into(),
                colour: 3,
                downloads: String::new(),
                strength: String::new(),
                gradient: Some(gradient.clone()),
            }],
            active_space: "studio".into(),
        };
        let text = serde_json::to_string(&shape).unwrap();
        assert!(text.contains("\"gradient\""), "{text}");
        let back: Shape = serde_json::from_str(&text).unwrap();
        assert_eq!(back.spaces[0].gradient, Some(gradient));
        assert_eq!(back.spaces[0].colour, 3, "the colour is kept beside it");

        // A list from before gradients writes back without the key.
        let plain = Shape {
            spaces: vec![SpaceDef::personal()],
            ..Shape::default()
        };
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("gradient"), "{text}");

        // Missing fields take their defaults.
        let partial: SpaceDef =
            serde_json::from_str(r##"{"id":"x","name":"X","gradient":{"colours":["#4285F5","#F59E33"]}}"##)
                .unwrap();
        let gradient = partial.gradient.unwrap();
        assert_eq!(gradient.angle, SpaceGradient::DEFAULT_ANGLE);
        assert!(!gradient.grain);
        assert!(gradient.usable());
    }

    fn damaged_gradient_never_costs_the_list() {
        for damaged in ["5", r#""x""#, r#"{"colours":"red"}"#, r##"{"colours":["#12"],"angle":"wide"}"##, r#"{"colours":[1,2]}"#, "[]", "null"] {
            let text = format!(
                r#"{{"tabs":[],"active":0,"recently_closed":[],"spaces":[{{"id":"p","name":"Personal","colour":4,"gradient":{damaged}}}],"active_space":"p"}}"#
            );
            let shape: Shape = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{damaged}: {error}"));
            assert_eq!(shape.spaces.len(), 1, "{damaged}");
            assert_eq!(shape.spaces[0].colour, 4, "{damaged}");
            let gradient = shape.spaces[0].gradient.clone();
            assert!(gradient.map(|g| !g.usable()).unwrap_or(true), "{damaged}");
        }
    }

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
    fn push_recent_keeps_newest_first_up_to_the_cap() {
        let mut shape = Shape::default();
        for i in 0..12 {
            shape.push_recent(Entry {
                url: format!("https://example.com/{i}"),
                title: String::new(),
                pinned: false,
                name: String::new(),
                split_url: String::new(),
                space: String::new(),
                touched: 0,
                let_go: 0,
            });
        }
        assert_eq!(shape.recently_closed.len(), RECENTLY_CLOSED_CAP);
        assert_eq!(shape.recently_closed[0].url, "https://example.com/11");
        assert_eq!(shape.recently_closed[9].url, "https://example.com/2");
    }

    #[test]
    fn ordered_puts_pins_first_keeping_order() {
        let entry = |host: &str, pinned: bool| Entry {
            url: format!("https://{host}/"),
            title: String::new(),
            pinned,
            name: String::new(),
            split_url: String::new(),
            space: String::new(),
            touched: 0,
            let_go: 0,
        };
        let shape = Shape {
            tabs: vec![
                entry("a.example", false),
                entry("b.example", true),
                entry("c.example", false),
                entry("d.example", true),
            ],
            active: 0,
            recently_closed: Vec::new(),
            spaces: Vec::new(),
            active_space: String::new(),
        };
        let ordered = shape.ordered();
        let hosts: Vec<&str> = ordered
            .iter()
            .map(|tab| tab.url.strip_prefix("https://").unwrap_or_default())
            .collect();
        assert_eq!(hosts, vec!["b.example/", "d.example/", "a.example/", "c.example/"]);
    }

    #[test]
    fn active_clamps_into_range() {
        let shape = Shape {
            tabs: vec![Entry {
                url: "https://example.com/".into(),
                title: String::new(),
                pinned: false,
                name: String::new(),
                split_url: String::new(),
                space: String::new(),
                touched: 0,
                let_go: 0,
            }],
            active: 9,
            recently_closed: Vec::new(),
            spaces: Vec::new(),
            active_space: String::new(),
        };
        assert_eq!(shape.restored_active(), Some(0));
        assert_eq!(Shape::default().restored_active(), None);
    }

    #[test]
    fn spaces_default_to_personal_and_filter_by_space() {
        let mut shape = Shape::default();
        assert_eq!(shape.spaces_or_default(), vec![SpaceDef::personal()]);
        // Entries from before spaces belong to Personal.
        shape.tabs = vec![
            Entry {
                url: "https://a.example/".into(),
                title: String::new(),
                pinned: false,
                name: String::new(),
                split_url: String::new(),
                space: String::new(),
                touched: 0,
                let_go: 0,
            },
            Entry {
                url: "https://b.example/".into(),
                title: String::new(),
                pinned: false,
                name: String::new(),
                split_url: String::new(),
                space: "work".into(),
                touched: 0,
                let_go: 0,
            },
            Entry {
                url: "https://c.example/".into(),
                title: String::new(),
                pinned: true,
                name: String::new(),
                split_url: String::new(),
                space: "work".into(),
                touched: 0,
                let_go: 0,
            },
        ];
        let work = shape.ordered_in("work");
        let hosts: Vec<&str> = work.iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(hosts, vec!["https://c.example/", "https://b.example/"]);
        assert_eq!(shape.ordered_in(FIRST_SPACE_ID).len(), 1);
        assert_eq!(space_of(&shape.tabs[0]), FIRST_SPACE_ID);
    }
}
