//! Platform-independent logic for Search on Linux.
//!
//! Each module here is a port of a Swift module in `Sources/Search` that
//! does not depend on AppKit, SwiftUI, or WebKit. The tests translate the
//! Swift regression probes, so a port is only done when the same cases
//! pass on both sides.

pub mod address;
pub mod registrable;
