//! Port (subset) of the bookmark models in `Sources/Search`:
//! `Bookmark` sites and folders, the Netscape bookmark-file parser
//! from `BookmarksFile.swift`, and a JSON store beside the session.
//!
//! The parser is hand-scanned rather than built on a regular
//! expression, because Rust's regex crate has no backreferences for
//! the matching close tag. The rules are the Swift ones: tags in any
//! case, closing list tags left out, the toolbar folder's pages go
//! to the top level, only http and https addresses are kept, and a
//! file cut short still yields what was open.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bookmark {
    Site { title: String, url: String },
    Folder { title: String, children: Vec<Bookmark> },
}

impl Bookmark {
    pub fn site(title: &str, url: &str) -> Bookmark {
        Bookmark::Site {
            title: title.to_string(),
            url: url.to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bookmarks {
    #[serde(default)]
    pub roots: Vec<Bookmark>,
}

impl Bookmarks {
    pub fn load(path: &Path) -> Bookmarks {
        let Ok(bytes) = std::fs::read(path) else {
            return Bookmarks::default();
        };
        serde_json::from_slice::<Bookmarks>(&bytes).unwrap_or_else(|_| {
            let quarantine = path.with_extension("json.broken");
            let _ = std::fs::rename(path, &quarantine);
            Bookmarks::default()
        })
    }

    pub fn save(&self, path: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = crate::paths::write_atomic(path, &bytes);
        }
    }

    pub fn contains(&self, url: &str) -> bool {
        fn has(nodes: &[Bookmark], url: &str) -> bool {
            nodes.iter().any(|node| match node {
                Bookmark::Site { url: u, .. } => u == url,
                Bookmark::Folder { children, .. } => has(children, url),
            })
        }
        has(&self.roots, url)
    }

    /// Every bookmarked site, folders flattened away.
    pub fn sites(&self) -> Vec<(String, String)> {
        fn collect(nodes: &[Bookmark], out: &mut Vec<(String, String)>) {
            for node in nodes {
                match node {
                    Bookmark::Site { title, url } => out.push((title.clone(), url.clone())),
                    Bookmark::Folder { children, .. } => collect(children, out),
                }
            }
        }
        let mut out = Vec::new();
        collect(&self.roots, &mut out);
        out
    }

    /// Bookmark the page at the top level. Returns false when it was
    /// already bookmarked somewhere.
    pub fn add(&mut self, title: &str, url: &str) -> bool {
        if self.contains(url) {
            return false;
        }
        self.roots.push(Bookmark::site(title, url));
        true
    }

    /// Remove a bookmarked page wherever it sits, pruning folders
    /// left empty. Returns true when it was bookmarked.
    pub fn remove_url(&mut self, url: &str) -> bool {
        fn remove(nodes: &mut Vec<Bookmark>, url: &str) -> bool {
                let mut removed = false;
                nodes.retain(|node| match node {
                    Bookmark::Site { url: u, .. } => {
                        if u == url {
                            removed = true;
                            false
                        } else {
                            true
                        }
                    }
                    Bookmark::Folder { .. } => true,
                });
                // Second pass for folders, which retain() above kept.
                for node in nodes.iter_mut() {
                    if let Bookmark::Folder { children, .. } = node {
                        removed = remove(children, url) || removed;
                    }
                }
                nodes.retain(|node| !matches!(node, Bookmark::Folder { children, .. } if children.is_empty()));
                removed
            }
        remove(&mut self.roots, url)
    }

    /// Bookmark the page if it is not bookmarked, and unbookmark it if
    /// it is. Returns true when the page is bookmarked afterwards.
    pub fn toggle(&mut self, title: &str, url: &str) -> bool {
        if self.contains(url) {
            self.remove_url(url);
            false
        } else {
            self.add(title, url)
        }
    }
}

/// Parse a Netscape bookmark file. Returns an empty list when the
/// text holds no bookmark list at all.
pub fn parse(text: &str) -> Vec<Bookmark> {
    if !contains_dl(text) {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut stack: Vec<(Option<String>, Vec<Bookmark>)> = Vec::new();
    let mut root: Vec<Bookmark> = Vec::new();
    let mut heading: Option<String> = None;
    let mut bar = false;

    fn append(
        stack: &mut Vec<(Option<String>, Vec<Bookmark>)>,
        root: &mut Vec<Bookmark>,
        node: Bookmark,
    ) {
        if let Some(top) = stack.last_mut() {
            top.1.push(node);
        } else {
            root.push(node);
        }
    }

    fn close_list(
        stack: &mut Vec<(Option<String>, Vec<Bookmark>)>,
        root: &mut Vec<Bookmark>,
    ) {
        let Some((title, nodes)) = stack.pop() else {
            return;
        };
        match title {
            Some(title) => append(stack, root, Bookmark::Folder {
                title,
                children: nodes,
            }),
            None => {
                if stack.is_empty() {
                    root.extend(nodes);
                } else if let Some(top) = stack.last_mut() {
                    top.1.extend(nodes);
                }
            }
        }
    }

    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = find_byte(&bytes[i..], b'<') else {
            break;
        };
        let start = i + rel;
        let Some((closing, name, after_name)) = read_tag_name(text, start) else {
            i = start + 1;
            continue;
        };
        let name = name.to_ascii_lowercase();
        if name == "dl" {
            let Some(end) = find_byte(&bytes[after_name..], b'>') else {
                break;
            };
            if closing {
                close_list(&mut stack, &mut root);
            } else if stack.len() >= 64 {
                stack.push((None, Vec::new()));
            } else if heading.is_none() && stack.is_empty() && root.is_empty() {
                stack.push((None, Vec::new()));
            } else if bar && stack.len() <= 1 {
                stack.push((None, Vec::new()));
            } else {
                stack.push((heading.clone().or_else(|| Some("Folder".into())), Vec::new()));
            }
            heading = None;
            bar = false;
            i = after_name + end + 1;
            continue;
        }
        if closing || (name != "h3" && name != "a") {
            i = after_name;
            continue;
        }
        let Some(gt) = find_byte(&bytes[after_name..], b'>') else {
            break;
        };
        let attrs = &text[after_name..after_name + gt];
        let content_start = after_name + gt + 1;
        let close_tag = format!("</{name}");
        let Some(close_rel) = find_ci(text, content_start, &close_tag) else {
            break;
        };
        let content = &text[content_start..close_rel];
        if name == "h3" {
            heading = Some(clean(content));
            bar = attribute(attrs, "PERSONAL_TOOLBAR_FOLDER")
                .map(|value| value.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
        } else if let Some(href) = attribute(attrs, "HREF") {
            if let Some(rest) = href.strip_prefix("http://").or_else(|| href.strip_prefix("https://")) {
                if !rest.is_empty() {
                    let title = clean(content);
                    let title = if title.is_empty() {
                        host_of(&href).unwrap_or_else(|| href.clone())
                    } else {
                        title
                    };
                    append(&mut stack, &mut root, Bookmark::site(&title, &href));
                }
            }
        }
        i = close_rel + close_tag.len();
    }
    while !stack.is_empty() {
        close_list(&mut stack, &mut root);
    }
    root
}

fn contains_dl(text: &str) -> bool {
    find_ci(text, 0, "<dl").is_some()
}

fn find_byte(haystack: &[u8], needle: u8) -> Option<usize> {
    haystack.iter().position(|&b| b == needle)
}

/// Case-insensitive byte search; `needle` must be lowercase ASCII.
/// Returns a byte index on a char boundary because callers only
/// search for ASCII needles in UTF-8 text at tag positions.
fn find_ci(text: &str, from: usize, needle: &str) -> Option<usize> {
    let haystack = &text.as_bytes()[from..];
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|pos| from + pos)
}

/// Read `<`, an optional `/`, and the tag name at `start`.
/// Returns (closing, name, index just past the name).
fn read_tag_name(text: &str, start: usize) -> Option<(bool, &str, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    Some((closing, &text[name_start..i], i))
}

fn attribute(attrs: &str, name: &str) -> Option<String> {
    let pos = find_ci(attrs, 0, &name.to_ascii_lowercase())?;
    let rest = &attrs[pos + name.len()..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?;
    let rest = rest.trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(decode(&stripped[..end]))
    } else if let Some(stripped) = rest.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        Some(decode(&stripped[..end]))
    } else {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(rest.len());
        Some(decode(&rest[..end]))
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    let host = host.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// A title without markup left in it, its entities decoded.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode(&out).trim().to_string()
}

fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = text.to_string();
    // Case-insensitive named entities, numbered ones next, and the
    // ampersand itself last, so "&amp;lt;" stays "&lt;".
    for (entity, ch) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
    ] {
        out = replace_ci(&out, entity, ch);
    }
    out = decode_numbered(&out);
    replace_ci(&out, "&amp;", "&")
}

fn replace_ci(text: &str, needle: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = find_ci(rest, 0, needle) {
        out.push_str(&rest[..pos]);
        out.push_str(replacement);
        rest = &rest[pos + needle.len()..];
    }
    out.push_str(rest);
    out
}

fn decode_numbered(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("&#") {
        let after = &rest[pos + 2..];
        let Some(semi) = after.find(';') else {
            break;
        };
        let entity = &after[..semi];
        let decoded = if let Some(hex) = entity.strip_prefix('x').or_else(|| entity.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else {
            entity.parse::<u32>().ok().and_then(char::from_u32)
        };
        out.push_str(&rest[..pos]);
        match decoded {
            Some(ch) => out.push(ch),
            None => out.push_str(&rest[pos..pos + 2 + semi + 1]),
        }
        rest = &rest[pos + 2 + semi + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
        <DL><p>\n\
        <DT><H3>Folder</H3>\n<DL><p>\n\
        <DT><A HREF=\"https://example.com/\">Example</A>\n\
        <DT><A HREF='https://www.rust-lang.org/'>Rust &amp; Co</A>\n\
        <DT><A HREF=\"mailto:someone@example.com\">Mail (skipped)</A>\n\
        </DL><p>\n\
        <DT><A HREF=\"https://duckduckgo.com/\">Search</A>\n\
        </DL><p>\n";

    #[test]
    fn parses_folders_sites_and_skips_mailto() {
        let roots = parse(SAMPLE);
        assert_eq!(roots.len(), 2);
        match &roots[0] {
            Bookmark::Folder { title, children } => {
                assert_eq!(title, "Folder");
                assert_eq!(children.len(), 2);
                assert_eq!(
                    children[1],
                    Bookmark::site("Rust & Co", "https://www.rust-lang.org/")
                );
            }
            other => panic!("expected folder, got {other:?}"),
        }
        assert_eq!(
            roots[1],
            Bookmark::site("Search", "https://duckduckgo.com/")
        );
    }

    #[test]
    fn toolbar_folder_pages_go_to_the_top() {
        let text = "<DL><p><DT><H3 PERSONAL_TOOLBAR_FOLDER=\"true\">Bar</H3><DL><p>\
            <DT><A HREF=\"https://example.com/\">Example</A></DL><p></DL><p>";
        let roots = parse(text);
        assert_eq!(roots, vec![Bookmark::site("Example", "https://example.com/")]);
    }

    #[test]
    fn decodes_entities_with_ampersand_last() {
        let roots = parse(
            "<DL><p><DT><A HREF=\"https://example.com/\">Fish &amp; Chips &#8212; &amp;lt;</A></DL>",
        );
        assert_eq!(
            roots,
            vec![Bookmark::site("Fish & Chips \u{2014} &lt;", "https://example.com/")]
        );
    }

    #[test]
    fn no_list_means_no_bookmarks() {
        assert!(parse("<html><body>hello</body></html>").is_empty());
    }

    #[test]
    fn unclosed_lists_still_count() {
        let roots = parse("<DL><p><DT><A HREF=\"https://example.com/\">Example</A>");
        assert_eq!(roots, vec![Bookmark::site("Example", "https://example.com/")]);
    }

    #[test]
    fn add_and_remove_url() {
        let mut bookmarks = Bookmarks::default();
        assert!(bookmarks.add("Example", "https://example.com/"));
        assert!(!bookmarks.add("Again", "https://example.com/"));
        assert!(bookmarks.remove_url("https://example.com/"));
        assert!(!bookmarks.remove_url("https://example.com/"));
        assert!(bookmarks.sites().is_empty());
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut bookmarks = Bookmarks::default();
        assert!(bookmarks.toggle("Example", "https://example.com/"));
        assert!(bookmarks.contains("https://example.com/"));
        assert!(!bookmarks.toggle("Example", "https://example.com/"));
        assert!(!bookmarks.contains("https://example.com/"));
        assert!(bookmarks.sites().is_empty());
    }
}
