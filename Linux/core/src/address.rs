//! Turning field text into a loadable address.
//!
//! Simplified port of the address rules in `Sources/Search/Address.swift`
//! for the first Linux milestone: a scheme stays, a bare host gains
//! `https://` (or `http://` for local names), and anything else is a
//! search. The full Swift rules (suggestions, trimming, per-site search
//! engines from Settings) come with the settings port.

const SEARCH_TEMPLATE: &str = "https://duckduckgo.com/?q=%s";

pub fn normalize(input: &str) -> String {
    normalize_with_engine(input, SEARCH_TEMPLATE)
}

/// Normalize with the chosen search engine's template. The template
/// carries `%s` where the words go, as in `Engine.swift`.
pub fn normalize_with_engine(input: &str, template: &str) -> String {
    let text = input.trim();
    host_form(text).unwrap_or_else(|| search_with(text, template))
}

/// Normalize as the Mac resolves an address (`Browser.destination`):
/// a place first, then a site shortcut (`yt cats`), then the
/// default engine's search.
pub fn normalize_with_keywords(
    input: &str,
    template: &str,
    keywords: &[crate::keyword::Keyword],
) -> String {
    let text = input.trim();
    if let Some(url) = host_form(text) {
        return url;
    }
    if let Some((keyword, rest)) = crate::keyword::find_match(text, keywords) {
        if let Some(url) = crate::engine::url_for(&rest, &keyword.template) {
            return url;
        }
    }
    search_with(text, template)
}

fn search_with(text: &str, template: &str) -> String {
    if template.contains("%s") {
        template.replace("%s", &percent_encode_query(text))
    } else {
        SEARCH_TEMPLATE.replace("%s", &percent_encode_query(text))
    }
}

/// The address `text` already is: a scheme carrying a place, or
/// a bare host. `None` when the words are a search instead.
pub(crate) fn host_form(text: &str) -> Option<String> {
    if let Some(rest) = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")) {
        if !rest.is_empty() && !rest.starts_with(' ') {
            return Some(text.to_string());
        }
    }
    let has_space = text.chars().any(char::is_whitespace);
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let looks_like_host = !has_space
        && (host.contains('.') || host.starts_with("localhost") || host.contains(':'));
    if looks_like_host {
        let local = host.starts_with("localhost")
            || host
                .split(':')
                .next()
                .is_some_and(|h| h.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && p.len() <= 3))
            && host.contains('.');
        let scheme = if local { "http://" } else { "https://" };
        return Some(format!("{scheme}{text}"));
    }
    None
}

fn percent_encode_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_host_gains_https() {
        assert_eq!(normalize("example.com"), "https://example.com");
        assert_eq!(normalize("  example.com/path?q=1  "), "https://example.com/path?q=1");
    }

    #[test]
    fn scheme_is_kept() {
        assert_eq!(normalize("https://example.com/a"), "https://example.com/a");
        assert_eq!(normalize("http://example.com/a"), "http://example.com/a");
    }

    #[test]
    fn local_names_use_http() {
        assert_eq!(normalize("localhost:8080/dev"), "http://localhost:8080/dev");
        assert_eq!(normalize("127.0.0.1:3000"), "http://127.0.0.1:3000");
    }

    #[test]
    fn words_become_a_search() {
        assert_eq!(
            normalize("swift webkit linux"),
            "https://duckduckgo.com/?q=swift+webkit+linux"
        );
        assert_eq!(normalize("a & b"), "https://duckduckgo.com/?q=a+%26+b");
    }

    #[test]
    fn a_keyword_sends_its_words_to_its_site() {
        let keywords = vec![crate::keyword::Keyword {
            id: "1".into(),
            keyword: "yt".into(),
            template: "https://www.youtube.com/results?search_query=%s".into(),
        }];
        assert_eq!(
            normalize_with_keywords("yt cats and dogs", SEARCH_TEMPLATE, &keywords),
            "https://www.youtube.com/results?search_query=cats%20and%20dogs"
        );
        // A place still wins over a shortcut, and words with no
        // shortcut still search.
        assert_eq!(
            normalize_with_keywords("example.com", SEARCH_TEMPLATE, &keywords),
            "https://example.com"
        );
        assert_eq!(
            normalize_with_keywords("cats and dogs", SEARCH_TEMPLATE, &keywords),
            "https://duckduckgo.com/?q=cats+and+dogs"
        );
        assert_eq!(
            normalize_with_keywords("yt", SEARCH_TEMPLATE, &keywords),
            "https://duckduckgo.com/?q=yt"
        );
    }

    #[test]
    fn words_use_the_given_engine() {
        assert_eq!(
            normalize_with_engine("swift linux", "https://www.google.com/search?q=%s"),
            "https://www.google.com/search?q=swift+linux"
        );
        assert_eq!(
            normalize_with_engine("example.com", "https://www.google.com/search?q=%s"),
            "https://example.com"
        );
    }
}
