//! Port of `Sources/Search/Engine.swift`: the search engines and
//! their URL templates, including how a custom engine is written,
//! checked, and used to turn words into an address.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Ecosia,
    Startpage,
    Kagi,
    Brave,
    Qwant,
    Custom,
}

impl Engine {
    /// The engine a fresh install uses, as on the Mac.
    pub const STANDARD: Engine = Engine::Google;

    pub const ALL: [Engine; 9] = [
        Engine::Google,
        Engine::DuckDuckGo,
        Engine::Bing,
        Engine::Ecosia,
        Engine::Startpage,
        Engine::Kagi,
        Engine::Brave,
        Engine::Qwant,
        Engine::Custom,
    ];

    pub fn title(&self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Ecosia => "Ecosia",
            Engine::Startpage => "Startpage",
            Engine::Kagi => "Kagi",
            Engine::Brave => "Brave Search",
            Engine::Qwant => "Qwant",
            Engine::Custom => "Custom",
        }
    }

    pub fn template(&self, custom: &str) -> String {
        match self {
            Engine::Google => "https://www.google.com/search?q=%s".into(),
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=%s".into(),
            Engine::Bing => "https://www.bing.com/search?q=%s".into(),
            Engine::Ecosia => "https://www.ecosia.org/search?q=%s".into(),
            Engine::Startpage => "https://www.startpage.com/sp/search?query=%s".into(),
            Engine::Kagi => "https://kagi.com/search?q=%s".into(),
            Engine::Brave => "https://search.brave.com/search?q=%s".into(),
            Engine::Qwant => "https://www.qwant.com/?q=%s".into(),
            Engine::Custom => {
                let written = written(custom);
                if accepts(&written) {
                    written
                } else {
                    Engine::STANDARD.template("")
                }
            }
        }
    }

    /// The name to show for this engine, resolving a custom one's
    /// host the way a person would name the site.
    pub fn name(&self, custom: &str) -> String {
        if *self != Engine::Custom {
            return self.title().to_string();
        }
        bare_host(&written(custom))
            .unwrap_or_else(|| Engine::STANDARD.title().to_string())
    }
}

/// A custom engine's address as people bring it: copied from another
/// browser with `{searchTerms}` where the words go, or typed without
/// its `https://`. Either is turned into template form.
pub fn written(template: &str) -> String {
    let mut text = template.trim().replace("{searchTerms}", "%s");
    if !text.is_empty() && !text.contains("://") {
        text = format!("https://{text}");
    }
    text
}

/// Whether a template is usable: a placeholder, and the same http or
/// https host on both sides of it.
pub fn accepts(template: &str) -> bool {
    host_of(template).is_some()
}

/// A template's host, with any leading `www.` dropped.
pub fn bare_host(template: &str) -> Option<String> {
    let host = host_of(template)?;
    Some(
        host.strip_prefix("www.")
            .map(|stripped| stripped.to_string())
            .unwrap_or(host),
    )
}

fn host_of(template: &str) -> Option<String> {
    let trimmed = template.trim();
    if !trimmed.contains("%s") {
        return None;
    }
    let with_a = trimmed.replace("%s", "a");
    let with_b = trimmed.replace("%s", "b");
    let host_a = split_host(&with_a)?;
    let host_b = split_host(&with_b)?;
    if host_a == host_b {
        Some(host_a)
    } else {
        None
    }
}

fn split_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

/// Words turned into a search address, or `None` for empty words.
/// Percent-encoding matches the Swift `unreserved` set: a space is
/// `%20`, not `+`.
pub fn url_for(text: &str, template: &str) -> Option<String> {
    let words = text.trim();
    if words.is_empty() {
        return None;
    }
    let escaped = percent_encode_unreserved(words);
    Some(template.replace("%s", &escaped))
}

fn percent_encode_unreserved(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_match_swift() {
        assert_eq!(Engine::Google.template(""), "https://www.google.com/search?q=%s");
        assert_eq!(Engine::DuckDuckGo.template(""), "https://duckduckgo.com/?q=%s");
        assert_eq!(Engine::Bing.template(""), "https://www.bing.com/search?q=%s");
        assert_eq!(Engine::Ecosia.template(""), "https://www.ecosia.org/search?q=%s");
        assert_eq!(
            Engine::Startpage.template(""),
            "https://www.startpage.com/sp/search?query=%s"
        );
        assert_eq!(Engine::Kagi.template(""), "https://kagi.com/search?q=%s");
        assert_eq!(Engine::Brave.template(""), "https://search.brave.com/search?q=%s");
        assert_eq!(Engine::Qwant.template(""), "https://www.qwant.com/?q=%s");
        assert_eq!(Engine::Brave.title(), "Brave Search");
        assert_eq!(Engine::STANDARD, Engine::Google);
    }

    #[test]
    fn written_normalizes_what_people_paste() {
        assert_eq!(written("  example.com/?q={searchTerms} "), "https://example.com/?q=%s");
        assert_eq!(written("https://example.com/?q=%s"), "https://example.com/?q=%s");
        assert_eq!(written(""), "");
    }

    #[test]
    fn accepts_and_bare_host() {
        assert!(accepts("https://example.com/?q=%s"));
        assert!(!accepts("https://example.com/"));
        assert!(!accepts("not a url at all"));
        assert!(!accepts("ftp://example.com/?q=%s"));
        assert_eq!(
            bare_host("https://www.example.com/?q=%s"),
            Some("example.com".into())
        );
        assert_eq!(
            Engine::Custom.name("https://www.example.com/?q=%s"),
            "example.com"
        );
    }

    #[test]
    fn custom_template_falls_back_to_the_standard() {
        assert_eq!(
            Engine::Custom.template("garbage"),
            Engine::STANDARD.template("")
        );
        assert_eq!(
            Engine::Custom.template("example.com/?q={searchTerms}"),
            "https://example.com/?q=%s"
        );
    }

    #[test]
    fn url_for_encodes_like_swift() {
        assert_eq!(
            url_for("a b&c", "https://www.google.com/search?q=%s"),
            Some("https://www.google.com/search?q=a%20b%26c".into())
        );
        assert_eq!(url_for("  ", "https://www.google.com/search?q=%s"), None);
        assert_eq!(
            url_for("café", "https://duckduckgo.com/?q=%s"),
            Some("https://duckduckgo.com/?q=caf%C3%A9".into())
        );
    }
}
