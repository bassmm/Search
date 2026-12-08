//! A tab keeps its sessionStorage through sleep. Port of
//! `KeptSession` in `Sources/Search/Sleep.swift`: a sleeping
//! tab's view is let go and the view made to wake it starts a
//! new browsing session, and sessionStorage goes with the old
//! one — so the page's own is read as it falls asleep and
//! written back as it wakes, before any of its scripts run.
//!
//! The page itself only: frames inside it lose theirs, as
//! before. Not for a private tab, so nothing of one is held
//! after its view goes. Not past `CAP`: sleep is there to
//! give memory back. Held in memory only, never in the
//! session file, and only until the woken page commits; a
//! later page in the same tab never gets it, so nothing the
//! page cleared since comes back.

/// Past this, a page's storage isn't kept: about half a
/// megabyte, as on the Mac.
pub const CAP: usize = 512 * 1024;

/// Read the current page's storage as it falls asleep:
/// `[origin, [[key, value], …]]` as JSON, or null.
pub const READ_JS: &str = "(() => { try { const s = sessionStorage; if (!s.length) return null; const items = []; for (let i = 0; i < s.length; i++) { const k = s.key(i); items.push([k, s.getItem(k)]); } return JSON.stringify([location.origin, items]); } catch (e) { return null; } })()";

/// Keep a captured storage only within the cap.
pub fn capture(json: String) -> Option<String> {
    if json.len() <= CAP {
        Some(json)
    } else {
        None
    }
}

/// The script that writes a kept storage back before the
/// woken page's own scripts run: only for the same origin,
/// and only into a session that's still empty.
pub fn restore_script(json: &str) -> String {
    format!(
        "(() => {{ try {{ const [origin, items] = {json}; if (location.origin !== origin || sessionStorage.length) return; for (const [k, v] of items) sessionStorage.setItem(k, v); }} catch (e) {{}} }})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_keeps_only_within_the_cap() {
        assert_eq!(capture("null".to_string()).as_deref(), Some("null"));
        let at_cap = "x".repeat(CAP);
        assert!(capture(at_cap).is_some());
        let over_cap = "x".repeat(CAP + 1);
        assert!(capture(over_cap).is_none());
    }

    #[test]
    fn restore_guards_the_origin_and_an_empty_session() {
        let script = restore_script(r#"["https://example.com",[["draft","hello"]]]"#);
        assert!(script.contains("location.origin !== origin"));
        assert!(script.contains("sessionStorage.length"));
        assert!(script.contains("sessionStorage.setItem(k, v)"));
        assert!(script.contains(r#"["https://example.com",[["draft","hello"]]]"#));
    }

    #[test]
    fn read_takes_keys_and_values_whole() {
        assert!(READ_JS.contains("sessionStorage"));
        assert!(READ_JS.contains("s.key(i)"));
        assert!(READ_JS.contains("JSON.stringify"));
    }
}
