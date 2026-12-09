//! Platform-independent logic for Search on Linux.
//!
//! Each module here is a port of a Swift module in `Sources/Search` that
//! does not depend on AppKit, SwiftUI, or WebKit. The tests translate the
//! Swift regression probes, so a port is only done when the same cases
//! pass on both sides.

pub mod address;
pub mod archive;
pub mod captive;
pub mod design;
pub mod downloads;
pub mod email_typo;
pub mod engine;
pub mod filter_rules;
pub mod prefs;
pub mod reader;
pub mod bookmarks;
pub mod curtain;
pub mod dns_retry;
pub mod dusk;
pub mod history;
pub mod import;
pub mod keyword;
pub mod kept;
pub mod passwords;
pub mod paths;
pub mod registrable;
pub mod selection;
pub mod session;
pub mod shield;
pub mod youtube;
