//! Port of `Sources/Search/Keyword.swift`: a shortcut typed
//! before the words. "yt cats" goes straight to YouTube's
//! search, whatever the default engine is. There is no bookmark
//! here, only the word and where it sends you.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyword {
    pub id: String,
    pub keyword: String,
    pub template: String,
}

impl Keyword {
    pub fn new(keyword: &str, template: &str) -> Keyword {
        Keyword {
            id: fresh_id(),
            keyword: keyword.to_string(),
            template: template.to_string(),
        }
    }

    /// What a row calls this: the site's own name, stood in for
    /// by its host, as `Engine.name(custom:)` does for the one
    /// default engine.
    pub fn name(&self) -> String {
        crate::engine::bare_host(&self.template).unwrap_or_else(|| self.template.clone())
    }

    /// `typed` starts with this keyword, a space, and something
    /// after it — the words to search with. `None` if the keyword
    /// is unset, there is no space, the word before it does not
    /// match, or nothing follows.
    fn matches(&self, typed: &str) -> Option<String> {
        let word = self.keyword.trim();
        if word.is_empty() {
            return None;
        }
        let space = typed.find(' ')?;
        if typed[..space].to_lowercase() != word.to_lowercase() {
            return None;
        }
        let rest = typed[space + 1..].trim();
        if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        }
    }
}

fn fresh_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{t:x}-{n:x}")
}

/// The first keyword in the list that `typed` names, and the
/// words to search it with — or nothing, if none were asked
/// for. One whose address would not be accepted today is
/// passed over rather than followed.
pub fn find_match<'a>(typed: &str, keywords: &'a [Keyword]) -> Option<(&'a Keyword, String)> {
    for keyword in keywords {
        if !accepts(&keyword.template) {
            continue;
        }
        if let Some(rest) = keyword.matches(typed) {
            return Some((keyword, rest));
        }
    }
    None
}

const MARK: &str = "SEARCHWORDSGOHERE";

/// An address a keyword may send its words to: http or https,
/// one site whatever is searched for, and a single `%s` in the
/// path, query, or fragment. Anywhere else, in the host or
/// before an `@`, the words would decide where you end up
/// rather than what you look for there.
pub fn accepts(template: &str) -> bool {
    let trimmed = template.trim();
    if !crate::engine::accepts(trimmed) {
        return false;
    }
    if trimmed.matches("%s").count() != 1 {
        return false;
    }
    let marked = trimmed.replace("%s", MARK);
    let Some((_, rest)) = marked.split_once("://") else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest[authority_end..].contains(MARK)
}

/// A site's search address as typed into Settings: one written
/// without its scheme (`www.youtube.com/results?search_query=%s`)
/// is taken as https, as the address field takes a site typed
/// without one.
pub fn address(template: &str) -> String {
    let trimmed = template.trim();
    if trimmed.is_empty() || trimmed.contains("://") {
        return trimmed.to_string();
    }
    match trimmed.chars().next() {
        Some(first) if first.is_alphanumeric() => format!("https://{trimmed}"),
        _ => trimmed.to_string(),
    }
}

/// Why `word` and `template` cannot be saved alongside
/// `among` yet, in a line Settings can show — or `None` when
/// they can.
pub fn problem(word: &str, template: &str, among: &[Keyword]) -> Option<String> {
    let word = word.trim();
    if word.is_empty() {
        return Some("A word to type first, like yt".to_string());
    }
    if word.chars().any(char::is_whitespace) {
        return Some("One word, with no spaces in it".to_string());
    }
    if let Some(taken) = among
        .iter()
        .find(|k| k.keyword.to_lowercase() == word.to_lowercase())
    {
        return Some(format!("{} already goes to {}", taken.keyword, taken.name()));
    }
    if !accepts(&address(template)) {
        return Some(
            "An http or https address with %s once, where the words go".to_string(),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yt() -> Keyword {
        Keyword {
            id: "1".into(),
            keyword: "yt".into(),
            template: "https://www.youtube.com/results?search_query=%s".into(),
        }
    }

    #[test]
    fn an_address_without_its_scheme_is_taken_as_https() {
        let typed = "www.youtube.com/results?search_query=%s";
        assert_eq!(address(typed), "https://www.youtube.com/results?search_query=%s");
        assert_eq!(problem("yt", typed, &[]), None);
    }

    #[test]
    fn an_address_with_a_scheme_is_left_as_it_is() {
        assert_eq!(address(" http://example.com/?q=%s "), "http://example.com/?q=%s");
        assert_eq!(address(""), "");
    }

    #[test]
    fn still_refused_without_the_words_mark() {
        assert!(problem("yt", "www.youtube.com/results?search_query=", &[]).is_some());
        assert!(problem("yt", "%s.example.com", &[]).is_some());
        assert!(problem("yt", "javascript:alert(%s)", &[]).is_some());
    }

    #[test]
    fn problem_says_why() {
        assert_eq!(
            problem(" ", "https://example.com/?q=%s", &[]).as_deref(),
            Some("A word to type first, like yt")
        );
        assert_eq!(
            problem("two words", "https://example.com/?q=%s", &[]).as_deref(),
            Some("One word, with no spaces in it")
        );
        assert_eq!(
            problem("YT", "https://example.com/?q=%s", &[yt()]).as_deref(),
            Some("yt already goes to youtube.com")
        );
    }

    #[test]
    fn accepts_only_the_words_place() {
        assert!(accepts("https://example.com/?q=%s"));
        assert!(accepts("https://example.com/a%s"));
        assert!(accepts("https://example.com/#%s"));
        assert!(!accepts("https://%s.example.com/"));
        assert!(!accepts("https://%s@example.com/"));
        assert!(!accepts("https://example.com/?q=%s&x=%s"));
        assert!(!accepts("https://example.com/"));
        assert!(!accepts("ftp://example.com/?q=%s"));
    }

    #[test]
    fn matching_needs_the_word_a_space_and_words() {
        let list = vec![yt()];
        let (keyword, rest) = find_match("yt cats and dogs", &list).unwrap();
        assert_eq!(keyword.keyword, "yt");
        assert_eq!(rest, "cats and dogs");
        assert!(find_match("YT cats", &list).is_some());
        assert_eq!(find_match("yt", &list), None);
        assert_eq!(find_match("yt ", &list), None);
        assert_eq!(find_match("cats yt", &list), None);
        assert_eq!(find_match("ytcats", &list), None);
    }

    #[test]
    fn a_refused_template_is_passed_over() {
        let bad = Keyword {
            id: "2".into(),
            keyword: "yt".into(),
            template: "https://%s.example.com/".into(),
        };
        assert_eq!(find_match("yt cats", &[bad]), None);
    }

    #[test]
    fn name_is_the_bare_host() {
        assert_eq!(yt().name(), "youtube.com");
        let odd = Keyword {
            id: "3".into(),
            keyword: "x".into(),
            template: "not an address".into(),
        };
        assert_eq!(odd.name(), "not an address");
    }
}
