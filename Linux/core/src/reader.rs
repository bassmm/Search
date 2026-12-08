//! Reading mode: the article, and nothing arranged around it.
//!
//! The page scripts are the Mac app's own, extracted from
//! `Reader.swift` by `scripts/extract-js.py` and included as assets.
//! The guess at the article is the old heuristic: the piece of the
//! page carrying the most prose, punished for every link inside it,
//! because prose is not made of links and navigation is.
//!
//! The site-published markdown twin (`Reader.twin` in Swift) is not
//! ported yet: it needs the Markdown renderer, which lands with the
//! AI and documents work. The guess alone matches the Mac behaviour
//! on pages without a twin, which is most of them.

pub const SHEET: &str = include_str!("../js/reader-sheet.js");
const PRESENT: &str = include_str!("../js/reader-present.js");
const SCRIPT_BODY: &str = include_str!("../js/reader-script.js");

/// The full script to evaluate in the page, with the sheet and the
/// chosen look handed to it. `look` is `"light"`, `"dark"`, or
/// `"system"`, as `Reader.present` reads it. The script answers
/// `"read"` when the article replaced the page, `"none"` when no
/// article was found.
pub fn script_for(look: &str) -> String {
    // Wrapped in a function because the Mac script answers with
    // top-level returns, which WebKitGTK's evaluator rejects
    // outside a function body.
    format!(
        "var sheet = {};\nvar readerLook = {};\n(function () {{\n{}\n{}\n}})();",
        serde_json::to_string(SHEET).unwrap_or_default(),
        serde_json::to_string(look).unwrap_or_default(),
        PRESENT,
        SCRIPT_BODY,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_carries_the_reader_look() {
        assert!(SHEET.contains("#office-reader"));
        assert!(SHEET.contains("prefers-color-scheme:dark"));
        assert!(SHEET.contains("--r-ground:#1c1c1c"));
    }

    #[test]
    fn script_carries_present_and_the_guess() {
        let script = script_for("dark");
        assert!(script.contains("function present("));
        assert!(script.contains("function prose("));
        assert!(script.contains("function best("));
        assert!(script.contains("office-reader"));
        assert!(script.contains("var readerLook = \"dark\";"));
        assert!(script.contains("var sheet = "));
    }
}
