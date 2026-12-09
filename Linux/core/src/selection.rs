//! Port of `Sources/Search/GoToSelection.swift`: what a
//! selection is as a place to go. The page script
//! (`js/selection-script.js`) tells the app what is selected on
//! the right-click itself, so the menu item can be named for
//! the address before WebKit's menu opens.

use std::collections::HashSet;

pub const SELECTION_JS: &str = include_str!("../js/selection-script.js");

/// How long a selection told by the page stays the menu's: the
/// menu comes up at once, and the next right-click tells its own.
pub const FRESH_MS: u64 = 1000;

/// The address the selected words are, or the one address in
/// them.
///
/// Taken whole first, as the address field takes what is typed:
/// "example.com", "localhost:3000/x", "https://a.b/c". What
/// prose puts around an address goes first — quotes, brackets,
/// a full stop or comma after it — and an address the page
/// broke over two lines is joined again. Failing that, words
/// with exactly one address in them ("see example.com/docs for
/// more") give that one; two or more give nothing, as there is
/// no telling which was meant. Only places on the web or this
/// machine's network: never mailto:, javascript: or a file.
pub fn url_in(selection: &str) -> Option<String> {
    let text = selection.trim();
    if text.is_empty() || text.chars().count() > 2048 {
        return None;
    }
    whole(text).or_else(|| within(text))
}

fn whole(text: &str) -> Option<String> {
    let mut candidate = text.to_string();
    // An address the page wrapped: no spaces, only the break.
    if candidate.contains('\n') {
        let lines: Vec<&str> = candidate.split('\n').map(|line| line.trim()).collect();
        if !lines.iter().all(|line| !line.contains(' ')) {
            return None;
        }
        candidate = lines.concat();
    }
    let candidate = trimmed(&candidate);
    if candidate.is_empty() || candidate.chars().any(char::is_whitespace) {
        return None;
    }
    // A scheme that is not http or https (mailto:, javascript:)
    // is no place to go, however host-like its tail reads. A
    // port (localhost:3000) is not a scheme: digits follow it.
    if let Some(colon) = candidate.find(':') {
        let head = &candidate[..colon];
        let after = &candidate[colon + 1..];
        let scheme_shaped = !head.is_empty()
            && head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if scheme_shaped
            && !after.starts_with("//")
            && !after.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return None;
        }
    }
    crate::address::host_form(&candidate)
}

/// The one address among the words. The Mac asks the system's
/// link detector; here the words that can only be places are
/// taken: one written with its scheme, localhost or a number,
/// or a bare dotted name whose ending is a real one.
fn within(text: &str) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let w = trimmed(word);
        if w.is_empty() {
            continue;
        }
        let head: String = w.chars().take_while(|c| *c != '/' && *c != ':').collect();
        let numbered = {
            let parts: Vec<&str> = head.split('.').collect();
            parts.len() == 4
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u8>().is_ok())
        };
        if w.contains("://")
            || head.eq_ignore_ascii_case("localhost")
            || numbered
            || looks_like_bare_host(&w)
        {
            if let Some(url) = whole(&w) {
                found.push(url);
            }
        }
    }
    let distinct: HashSet<&str> = found.iter().map(|url| url.as_str()).collect();
    if distinct.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

fn looks_like_bare_host(word: &str) -> bool {
    let authority = word.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if authority.starts_with('[') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    if !labels.iter().all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

/// Quotes, brackets and sentence punctuation that prose puts
/// around an address, taken off its ends. A closing bracket
/// stays when the address opened one
/// (en.wikipedia.org/wiki/Swift_(language)).
pub fn trimmed(text: &str) -> String {
    const PAIRS: [(char, char); 9] = [
        ('(', ')'),
        ('[', ']'),
        ('<', '>'),
        ('{', '}'),
        ('"', '"'),
        ('\'', '\''),
        ('\u{201c}', '\u{201d}'),
        ('\u{2018}', '\u{2019}'),
        ('\u{00ab}', '\u{00bb}'),
    ];
    let mut s: Vec<char> = text.chars().collect();
    loop {
        if s.is_empty() {
            break;
        }
        let first = s[0];
        let last = s[s.len() - 1];
        if s.len() > 1 {
            if let Some((_, close)) = PAIRS.iter().find(|(open, _)| *open == first) {
                if *close == last {
                    s.remove(0);
                    s.pop();
                    continue;
                }
            }
        }
        if ".,;:!?".contains(last) {
            s.pop();
            continue;
        }
        if let Some((open, _)) = PAIRS.iter().find(|(_, close)| *close == last) {
            let opens = s.iter().filter(|c| **c == *open).count();
            let closes = s.iter().filter(|c| **c == last).count();
            if *open == last {
                if closes % 2 == 1 {
                    s.pop();
                    continue;
                }
            } else if closes > opens {
                s.pop();
                continue;
            }
        }
        if let Some((_, close)) = PAIRS.iter().find(|(open, _)| *open == first) {
            let opens = s.iter().filter(|c| **c == first).count();
            let closes = s.iter().filter(|c| **c == *close).count();
            if *close == first {
                if opens % 2 == 1 {
                    s.remove(0);
                    continue;
                }
            } else if opens > closes {
                s.remove(0);
                continue;
            }
        }
        break;
    }
    s.into_iter().collect()
}

/// The item's name: Go to example.com/docs, cut short in the
/// middle of a long one as Safari does, and without the
/// scheme or a lone "/".
pub fn title(url: &str) -> String {
    let mut shown = url.to_string();
    if let Some(idx) = shown.find("://") {
        shown = shown[idx + 3..].to_string();
    }
    if shown.ends_with('/') {
        let rest = &shown[..shown.len() - 1];
        if !rest.contains('/') {
            shown = rest.to_string();
        }
    }
    let chars: Vec<char> = shown.chars().collect();
    if chars.len() > 40 {
        let head: String = chars[..20].iter().collect();
        let tail: String = chars[chars.len() - 19..].iter().collect();
        shown = format!("{head}\u{2026}{tail}");
    }
    format!("Go to {shown}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_selection_taken_first() {
        assert_eq!(url_in("example.com"), Some("https://example.com".into()));
        assert_eq!(
            url_in("https://a.b/c"),
            Some("https://a.b/c".into())
        );
        assert_eq!(
            url_in("localhost:3000/x"),
            Some("http://localhost:3000/x".into())
        );
        assert_eq!(url_in("  example.com  "), Some("https://example.com".into()));
    }

    #[test]
    fn prose_around_an_address_goes_first() {
        assert_eq!(url_in("\"example.com\""), Some("https://example.com".into()));
        assert_eq!(url_in("(example.com)."), Some("https://example.com".into()));
        assert_eq!(
            url_in("en.wikipedia.org/wiki/Swift_(language)"),
            Some("https://en.wikipedia.org/wiki/Swift_(language)".into())
        );
        assert_eq!(url_in("exam\nple.com"), Some("https://example.com".into()));
    }

    #[test]
    fn one_address_among_words() {
        assert_eq!(
            url_in("see example.com/docs for more"),
            Some("https://example.com/docs".into())
        );
        assert_eq!(
            url_in("the router at 192.168.1.20/admin knows"),
            Some("http://192.168.1.20/admin".into())
        );
        assert_eq!(
            url_in("dev on localhost:3000 today"),
            Some("http://localhost:3000".into())
        );
    }

    #[test]
    fn two_addresses_give_nothing() {
        assert_eq!(url_in("see example.com and example.org"), None);
        assert_eq!(url_in("just some ordinary words here"), None);
        assert_eq!(url_in(""), None);
        assert_eq!(url_in("mailto:a@b.com"), None);
        assert_eq!(url_in("javascript:alert(1)"), None);
    }

    #[test]
    fn title_drops_the_scheme_and_shortens_the_middle() {
        assert_eq!(title("https://example.com/docs"), "Go to example.com/docs");
        assert_eq!(title("https://example.com/"), "Go to example.com");
        let long = format!("https://example.com/{}", "a".repeat(40));
        let shown = title(&long);
        assert!(shown.starts_with("Go to example.com/"));
        assert!(shown.contains('\u{2026}'));
        assert_eq!(shown.chars().count(), "Go to ".len() + 40);
    }

    #[test]
    fn script_carries_the_relay() {
        assert!(SELECTION_JS.contains("__officeSelection"));
        assert!(SELECTION_JS.contains("officeSelection"));
        assert!(SELECTION_JS.contains("contextmenu"));
    }
}
