//! Port of `Sources/Search/FilterRules.swift`: uBlock Origin and
//! Adblock Plus filter syntax (EasyList and a user's own lines)
//! converted to WebKit content rules. Order matters because an
//! exception resets everything before it in a list: cosmetic
//! exceptions run before network blocks, and every exception is
//! reserved a slot in each chunk before any blocking rule is
//! added. WebKit accepts at most about 150,000 rules per list,
//! so a big list is cut into chunks that each repeat the
//! exceptions.

use serde_json::{json, Value};

const CHUNK_LIMIT: usize = 150_000;
const MAX_CHUNKS: usize = 8;
const SELECTORS_PER_RULE: usize = 1_000;

const RESOURCE_TYPES: &[(&str, &[&str])] = &[
    ("script", &["script"]),
    ("image", &["image"]),
    ("stylesheet", &["style-sheet"]),
    ("font", &["font"]),
    ("media", &["media"]),
    ("xmlhttprequest", &["raw", "fetch"]),
    ("xhr", &["raw", "fetch"]),
    ("subdocument", &["child-document"]),
    ("popup", &["popup"]),
    ("websocket", &["websocket"]),
    ("other", &["other"]),
    ("ping", &["ping"]),
];

/// The order exceptions reset in: generics, their exceptions,
/// site cosmetics, their exceptions, network blocks, network
/// exceptions last (each exception only resets what precedes it
/// within a chunk).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Generic = 0,
    GenericException = 1,
    Site = 2,
    CosmeticException = 3,
    Block = 4,
    Exception = 5,
}

const KINDS: [Kind; 6] = [
    Kind::Generic,
    Kind::GenericException,
    Kind::Site,
    Kind::CosmeticException,
    Kind::Block,
    Kind::Exception,
];

impl Kind {
    fn is_exception(self) -> bool {
        matches!(
            self,
            Kind::GenericException | Kind::CosmeticException | Kind::Exception
        )
    }
}

/// What a conversion comes to: the chunks to compile (each a
/// content-rule list), how many rules they hold between them
/// (exceptions counted once, though each chunk repeats them),
/// and how many lines were left out.
pub struct Converted {
    pub chunks: Vec<Vec<Value>>,
    pub count: usize,
    pub skipped: usize,
}

/// Convert filter text (one filter per line, lists joined) to
/// WebKit rules in chunks.
pub fn convert(text: &str) -> Converted {
    let mut groups: Vec<Vec<Value>> = vec![Vec::new(); 6];
    let mut generic: Vec<String> = Vec::new();
    let mut count = 0usize;
    let mut skipped = 0usize;
    let lines: Vec<&str> = text.lines().collect();

    // Reserve room for every exception in each chunk before
    // adding any blocking rules. Keep at least one slot for a
    // blocking rule.
    let mut exceptions = 0usize;
    for raw in &lines {
        let line = raw.trim();
        if !line.starts_with("@@") {
            continue;
        }
        let converted = if is_unsupported_cosmetic(line) || line.contains("##") {
            None
        } else {
            network(line)
        };
        match converted.filter(|(_, rules)| rules.len() < CHUNK_LIMIT - exceptions) {
            Some((kind, rules)) => {
                groups[kind as usize].extend(rules.iter().cloned());
                exceptions += rules.len();
            }
            None => skipped += 1,
        }
    }

    let capacity = CHUNK_LIMIT - exceptions;
    let limit = capacity * MAX_CHUNKS;
    for raw in &lines {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with("@@")
            || (line.starts_with('[') && line.to_lowercase().starts_with("[adblock"))
        {
            continue;
        }
        if !(count < limit || (!generic.is_empty() && generic.len() < SELECTORS_PER_RULE)) {
            skipped += 1;
            continue;
        }
        if is_unsupported_cosmetic(line) {
            skipped += 1;
        } else if let Some(separator) = line.find("##") {
            let sites = &line[..separator];
            let selector = line[separator + 2..].trim();
            if !supported_selector(selector) {
                skipped += 1;
                continue;
            }
            if sites.is_empty() {
                if generic.len() == SELECTORS_PER_RULE {
                    groups[Kind::Generic as usize]
                        .push(cosmetic(&generic.join(", "), None));
                    generic.clear();
                }
                if generic.is_empty() {
                    count += 1;
                }
                generic.push(selector.to_string());
            } else if count < limit {
                match domains(sites, ',') {
                    Some(domains) => {
                        groups[Kind::Site as usize].push(cosmetic(selector, Some(&domains)));
                        count += 1;
                    }
                    None => skipped += 1,
                }
            } else {
                skipped += 1;
            }
        } else {
            match network(line) {
                Some((kind, rules)) if rules.len() <= limit - count => {
                    groups[kind as usize].extend(rules.iter().cloned());
                    count += rules.len();
                }
                _ => skipped += 1,
            }
        }
    }
    if !generic.is_empty() {
        groups[Kind::Generic as usize].push(cosmetic(&generic.join(", "), None));
    }
    if count + exceptions == 0 {
        return Converted {
            chunks: Vec::new(),
            count: 0,
            skipped,
        };
    }

    let chunk_count = ((count + capacity - 1) / capacity).max(1);
    let mut offsets = [0usize; 6];
    let mut chunks = Vec::with_capacity(chunk_count);
    for _ in 0..chunk_count {
        let mut available = capacity;
        let mut chunk: Vec<Value> = Vec::new();
        for kind in KINDS {
            let index = kind as usize;
            if kind.is_exception() {
                chunk.extend(groups[index].iter().cloned());
            } else {
                let start = offsets[index];
                let end = groups[index].len().min(start + available);
                chunk.extend(groups[index][start..end].iter().cloned());
                offsets[index] = end;
                available -= end - start;
            }
        }
        chunks.push(chunk);
    }
    Converted {
        chunks,
        count: count + exceptions,
        skipped,
    }
}

/// A filter subscription address as written, normalized
/// (`CustomFilters.subscriptionURL`): HTTPS only, host lowered,
/// no fragment, the default port dropped, an empty path read as
/// the server's root. Anything else is refused.
pub fn subscription_url(text: &str) -> Option<String> {
    let value = text.trim();
    let (scheme, rest) = value.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let host = &inner[..close];
        let tail = &inner[close + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':')?.parse::<u16>().ok()?)
        };
        (format!("[{}]", host.to_lowercase()), port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (
                host.to_lowercase(),
                Some(port.parse::<u16>().ok()?),
            ),
            None => (authority.to_lowercase(), None),
        }
    };
    if host.is_empty() {
        return None;
    }
    let mut tail = &rest[authority_end..];
    if let Some(hash) = tail.find('#') {
        tail = &tail[..hash];
    }
    let path = if tail.is_empty() {
        "/".to_string()
    } else if let Some(query) = tail.strip_prefix('?') {
        format!("/?{query}")
    } else {
        tail.to_string()
    };
    Some(match port {
        Some(443) | None => format!("https://{host}{path}"),
        Some(port) => format!("https://{host}:{port}{path}"),
    })
}

fn is_unsupported_cosmetic(line: &str) -> bool {
    ["#@#", "#?#", "#$#", "#%#", "#@?#", "#@$#", "#@%#"]
        .iter()
        .any(|needle| line.contains(needle))
}

fn supported_selector(selector: &str) -> bool {
    const UNSUPPORTED: &[&str] = &[
        ":has-text(",
        ":contains(",
        ":matches-",
        ":upward(",
        ":xpath(",
        ":min-text-length(",
        ":watch-attr(",
        ":remove(",
        ":style(",
        ":nth-ancestor(",
        ":contains-",
        ":-abp-",
    ];
    !selector.is_empty()
        && !selector.starts_with("+js")
        && !selector.starts_with('^')
        && !UNSUPPORTED
            .iter()
            .any(|needle| selector.to_lowercase().contains(needle))
}

fn cosmetic(selector: &str, domains: Option<&Value>) -> Value {
    let mut trigger = json!({ "url-filter": ".*" });
    if let Some(domains) = domains {
        if let Some(if_domain) = domains.get("if-domain") {
            trigger["if-domain"] = if_domain.clone();
        }
        if let Some(unless_domain) = domains.get("unless-domain") {
            trigger["unless-domain"] = unless_domain.clone();
        }
    }
    json!({
        "trigger": trigger,
        "action": { "type": "css-display-none", "selector": selector },
    })
}

/// The domain condition for a comma- (cosmetics) or pipe-
/// (network options) separated list: all included or all
/// excluded, each WebKit's "*" form. Mixed, or any item not a
/// plain domain, is refused.
fn domains(text: &str, separator: char) -> Option<Value> {
    let mut includes: Vec<String> = Vec::new();
    let mut excludes: Vec<String> = Vec::new();
    for item in text.to_lowercase().split(separator) {
        let (negated, host) = match item.strip_prefix('~') {
            Some(rest) => (true, rest),
            None => (false, item),
        };
        if !valid_domain(host) {
            return None;
        }
        if negated {
            excludes.push(format!("*{host}"));
        } else {
            includes.push(format!("*{host}"));
        }
    }
    if !includes.is_empty() && !excludes.is_empty() {
        return None;
    }
    if includes.is_empty() {
        Some(json!({ "unless-domain": excludes }))
    } else {
        Some(json!({ "if-domain": includes }))
    }
}

fn valid_domain(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn network(line: &str) -> Option<(Kind, Vec<Value>)> {
    let exception = line.starts_with("@@");
    let filter = if exception { &line[2..] } else { line };
    let regex_end = if filter.starts_with('/') {
        filter.rfind('/')
    } else {
        None
    };
    let split_from = regex_end.map(|at| at + 1).unwrap_or(0);
    let option_start = filter[split_from..].find('$').map(|at| split_from + at);
    let pattern = &filter[..option_start.unwrap_or(filter.len())];
    let options: Vec<String> = match option_start {
        Some(at) => filter[at + 1..]
            .to_lowercase()
            .split(',')
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    };
    let patterns = patterns(pattern, exception)?;

    let mut trigger = serde_json::Map::new();
    let mut types: Vec<String> = Vec::new();
    let mut scope: Option<Kind> = None;
    for option in &options {
        match option.as_str() {
            "third-party" | "3p" => {
                if trigger.contains_key("load-type") {
                    return None;
                }
                trigger.insert("load-type".into(), json!(["third-party"]));
            }
            "~third-party" | "1p" => {
                if trigger.contains_key("load-type") {
                    return None;
                }
                trigger.insert("load-type".into(), json!(["first-party"]));
            }
            "match-case" => {
                trigger.insert("url-filter-is-case-sensitive".into(), json!(true));
            }
            "important" => {}
            "document" | "elemhide" | "generichide" => {
                if !exception || scope.is_some() {
                    return None;
                }
                scope = Some(match option.as_str() {
                    "document" => Kind::Exception,
                    "elemhide" => Kind::CosmeticException,
                    _ => Kind::GenericException,
                });
            }
            value if value.starts_with("domain=") => {
                if trigger.contains_key("if-domain") || trigger.contains_key("unless-domain") {
                    return None;
                }
                let found = domains(&value[7..], '|')?;
                if let Value::Object(found) = found {
                    for (key, val) in found {
                        trigger.entry(key).or_insert(val);
                    }
                }
            }
            value => {
                let mapped = RESOURCE_TYPES
                    .iter()
                    .find(|(name, _)| *name == value)
                    .map(|(_, types)| *types)?;
                for mapped_type in mapped {
                    if !types.iter().any(|t| t == mapped_type) {
                        types.push(mapped_type.to_string());
                    }
                }
            }
        }
    }

    let action = json!({ "type": if exception { "ignore-previous-rules" } else { "block" } });
    if let Some(scope) = scope {
        // WebKit accepts only one top-level URL/domain condition.
        if !types.is_empty()
            || trigger.contains_key("if-domain")
            || trigger.contains_key("unless-domain")
            || trigger.contains_key("load-type")
        {
            return None;
        }
        if trigger.remove("url-filter-is-case-sensitive").is_some() {
            trigger.insert("top-url-filter-is-case-sensitive".into(), json!(true));
        }
        trigger.insert("url-filter".into(), json!(".*"));
        trigger.insert("if-top-url".into(), json!(patterns));
        return Some((
            scope,
            vec![json!({ "trigger": trigger, "action": action })],
        ));
    }
    if !types.is_empty() {
        types.sort();
        trigger.insert("resource-type".into(), json!(types));
    }
    let rules = patterns
        .iter()
        .map(|pattern| {
            let mut match_trigger = trigger.clone();
            match_trigger.insert("url-filter".into(), json!(pattern));
            json!({ "trigger": match_trigger, "action": action.clone() })
        })
        .collect();
    Some((if exception { Kind::Exception } else { Kind::Block }, rules))
}

fn patterns(filter: &str, exception: bool) -> Option<Vec<String>> {
    if filter.is_empty() || !filter.bytes().all(|b| (32..=126).contains(&b)) {
        return None;
    }
    if filter.chars().count() > 2 && filter.starts_with('/') && filter.ends_with('/') {
        let regex = &filter[1..filter.len() - 1];
        return if supported_regex(regex) {
            Some(vec![regex.to_string()])
        } else {
            None
        };
    }
    let mut rest = filter;
    let mut prefix = String::new();
    let mut host_length = 0usize;
    let mut domain_only = false;
    if let Some(stripped) = rest.strip_prefix("||") {
        rest = stripped;
        let host_end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '*')))
            .unwrap_or(rest.len());
        let host = &rest[..host_end];
        if !host.chars().any(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        if !valid_domain(&host.replace('*', "x")) {
            return None;
        }
        host_length = host.chars().count();
        // A block for a whole domain (`||host^`) takes a short
        // pattern: with ~1M of them WebKit compiles and matches
        // the long one far slower. The host still has to follow
        // `//`, a dot or the `@` of credentials, so `user@host`
        // is caught, and a colon may end it, so `host:x@other`
        // is blocked too (only a made-up URL is). An exception
        // keeps the exact pattern, so it never lets
        // `allowed:x@tracker` through.
        domain_only = &rest[host_length..] == "^";
        prefix = if domain_only && !exception {
            "^[a-z]+://([^/?#]*[.@])?".to_string()
        } else {
            "^[a-z][a-z0-9+.\\-]*://([^/?#@]+@)?([^/:?#@]+\\.)?".to_string()
        };
    } else if let Some(stripped) = rest.strip_prefix('|') {
        rest = stripped;
        prefix = "^".to_string();
    }
    let anchored_end = rest.ends_with('|');
    if anchored_end {
        rest = &rest[..rest.len() - 1];
    }
    if rest.is_empty() || rest.contains('|') {
        return None;
    }
    let trailing_separator = rest.ends_with('^');
    if trailing_separator {
        rest = &rest[..rest.len() - 1];
    }
    if !rest.chars().any(|c| c != '*' && c != '^') {
        return None;
    }
    const SEPARATOR: &str = "[^A-Za-z0-9_.%\\-]";
    let mut pattern = prefix;
    let mut wildcard = false;
    for (offset, character) in rest.chars().enumerate() {
        match character {
            '*' => {
                if !wildcard {
                    pattern += if offset < host_length {
                        "[^/:?#@]*"
                    } else {
                        ".*"
                    };
                }
            }
            '^' => pattern += SEPARATOR,
            _ => {
                if "\\.[]{}()+?$".contains(character) {
                    pattern.push('\\');
                }
                pattern.push(character);
            }
        }
        wildcard = character == '*';
    }
    let end = if anchored_end { "$" } else { "" };
    if domain_only {
        // WebKit supplies a canonical URL with a path boundary.
        // An exception requires that boundary even after a
        // port, so credentials cannot match.
        return Some(vec![format!(
            "{pattern}{}",
            if exception { "(:[0-9]+)?[/?#]" } else { "[/:]" }
        )]);
    }
    // WebKit has no alternation. Other trailing separators match
    // a boundary character or the end of the URL.
    if trailing_separator {
        Some(vec![
            format!("{pattern}{SEPARATOR}{end}"),
            format!("{pattern}$"),
        ])
    } else {
        Some(vec![format!("{pattern}{end}")])
    }
}

fn supported_regex(regex: &str) -> bool {
    // Admit a conservative subset: literal escapes, simple
    // character classes and quantifiers, and anchors at the
    // ends only.
    const ATOM: &str = r"(?:\\[\\./\[\]{}()*+?$^\-|]|[^\[\]\\(){}|^$*+?]|\[\^?(?:[A-Za-z0-9_.:/?=&%#@]|-)+\])";
    let subset = format!(r"^\^?(?:{ATOM}[?+*]?)+\$?$");
    if regex.len() > 512 {
        return false;
    }
    let Ok(subset_re) = regex::Regex::new(&subset) else {
        return false;
    };
    if !subset_re.is_match(regex) {
        return false;
    }
    match regex::Regex::new(regex) {
        Ok(compiled) => compiled.find("").is_none(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert_single(text: &str) -> (Vec<Value>, usize) {
        let result = convert(text);
        assert_eq!(result.chunks.len(), 1, "expected one chunk");
        (result.chunks.into_iter().next().unwrap_or_default(), result.skipped)
    }

    fn trigger(rule: &Value) -> &Value {
        &rule["trigger"]
    }

    fn action(rule: &Value) -> &str {
        rule["action"]["type"].as_str().unwrap_or("")
    }

    fn matches(patterns: &[String], url: &str) -> bool {
        patterns
            .iter()
            .filter_map(|pattern| regex::Regex::new(pattern).ok())
            .any(|re| re.is_match(url))
    }

    fn url_filters(rules: &[Value]) -> Vec<String> {
        rules
            .iter()
            .map(|rule| trigger(rule)["url-filter"].as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn domain_anchor_only_matches_the_host_and_its_subdomains() {
        let (rules, skipped) = convert_single("||ads.example.com^");
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 1);
        let patterns = url_filters(&rules);
        for url in [
            "https://ads.example.com/x",
            "https://sub.ads.example.com/",
            "http://ads.example.com/",
            "https://ads.example.com:8443/x",
            "wss://ads.example.com/socket",
            "https://ads.example.com:123@evil.test/",
            "https://user@ads.example.com/",
            "https://user:pw@sub.ads.example.com:8443/x",
            "https://a.b@ads.example.com/",
        ] {
            assert!(matches(&patterns, url), "{url}");
        }
        for url in [
            "https://notads.example.com/",
            "https://ads.example.com.evil.test/",
            "https://example.com/ads.example.com/x",
            "https://ads.example.com@evil.test/",
            "https://user@notads.example.com/",
            "https://ads.example.com.evil.test@x.test/",
            "https://evil.test/?u=.ads.example.com/",
            "https://evil.test/@ads.example.com/",
        ] {
            assert!(!matches(&patterns, url), "{url}");
        }
    }

    #[test]
    fn domain_only_exception_never_reaches_into_credentials() {
        let (rules, _) = convert_single("@@||good.example.com^");
        assert_eq!(rules.len(), 1);
        let patterns = url_filters(&rules);
        for url in [
            "https://good.example.com/",
            "https://sub.good.example.com:8443/x",
            "https://user@good.example.com/",
        ] {
            assert!(matches(&patterns, url), "{url}");
        }
        for url in [
            "https://good.example.com:123@tracker.test/",
            "https://good.example.com@tracker.test/",
            "https://notgood.example.com/",
            "https://good.example.com.tracker.test/",
        ] {
            assert!(!matches(&patterns, url), "{url}");
        }
    }

    #[test]
    fn domain_anchor_with_path_keeps_the_long_prefix() {
        let (rules, skipped) = convert_single("||ads.example.com/path");
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 1);
        assert_eq!(
            trigger(&rules[0])["url-filter"],
            "^[a-z][a-z0-9+.\\-]*://([^/?#@]+@)?([^/:?#@]+\\.)?ads\\.example\\.com/path"
        );
    }

    #[test]
    fn domain_only_pattern_is_short_and_has_no_alternation() {
        let (rules, skipped) = convert_single("||ads.example.com^");
        assert_eq!(skipped, 0);
        let pattern = trigger(&rules[0])["url-filter"].as_str().unwrap();
        assert!(!pattern.contains('|'));
        assert!(pattern.len() < 60);
    }

    #[test]
    fn network_options_and_exception_ordering() {
        let (rules, skipped) = convert_single(
            "@@||example.com^$document\n@@safe.js$script\nblocked.js$third-party,script,match-case\nother$1p,xhr,important",
        );
        assert_eq!(skipped, 0);
        let actions: Vec<&str> = rules.iter().map(action).collect();
        assert_eq!(
            actions,
            ["block", "block", "ignore-previous-rules", "ignore-previous-rules"]
        );
        let block = trigger(&rules[0]);
        assert_eq!(block["load-type"], json!(["third-party"]));
        assert_eq!(block["resource-type"], json!(["script"]));
        assert_eq!(block["url-filter-is-case-sensitive"], json!(true));
        assert_eq!(trigger(&rules[1])["load-type"], json!(["first-party"]));
        assert_eq!(trigger(&rules[1])["resource-type"], json!(["fetch", "raw"]));
        let document = trigger(&rules[2]);
        assert_eq!(document["url-filter"], ".*");
        let top = document["if-top-url"]
            .as_array()
            .expect("if-top-url")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect::<Vec<_>>();
        assert!(matches(&top, "https://www.example.com/"));
    }

    #[test]
    fn network_domain_options_and_cosmetics() {
        let (rules, skipped) = convert_single(
            "resource$domain=example.com|news.test\nanother$domain=~example.com\n##.generic\n##.also-generic\na.com,b.com##.site\n~a.com##.outside",
        );
        assert_eq!(skipped, 0);
        assert_eq!(rules.len(), 5);
        assert_eq!(rules[0]["action"], json!({"type": "css-display-none", "selector": ".generic, .also-generic"}));
        assert_eq!(trigger(&rules[1])["if-domain"], json!(["*a.com", "*b.com"]));
        assert_eq!(trigger(&rules[2])["unless-domain"], json!(["*a.com"]));
        assert_eq!(
            trigger(&rules[3])["if-domain"],
            json!(["*example.com", "*news.test"])
        );
        assert_eq!(trigger(&rules[4])["unless-domain"], json!(["*example.com"]));
    }

    #[test]
    fn cosmetic_exceptions_run_before_network_rules() {
        let (rules, skipped) = convert_single(
            "@@||site.test^$elemhide\n@@||site.test^$generichide\nsite.test##.site\n##.generic\nads.js",
        );
        assert_eq!(skipped, 0);
        let actions: Vec<&str> = rules.iter().map(action).collect();
        assert_eq!(
            actions,
            [
                "css-display-none",
                "ignore-previous-rules",
                "css-display-none",
                "ignore-previous-rules",
                "block"
            ]
        );
        assert!(trigger(&rules[1]).get("if-top-url").is_some());
        assert!(trigger(&rules[3]).get("if-top-url").is_some());
    }

    #[test]
    fn anchors_separators_wildcards_and_safe_regex() {
        let (rules, skipped) =
            convert_single("|https://example.com/ads^*pixel.js|\n/asset[0-9]+\\.png$/");
        assert_eq!(skipped, 0);
        let patterns = url_filters(&rules);
        assert!(matches(&patterns[..1], "https://example.com/ads/a/pixel.js"));
        assert!(!matches(&patterns[..1], "https://example.com/adstuff/pixel.js"));
        assert!(!matches(
            &patterns[..1],
            "https://example.com/ads/a/pixel.js?x"
        ));
        assert!(matches(&patterns[1..], "https://example.com/asset20.png"));
    }

    #[test]
    fn subscription_addresses_are_https_only_and_normalized() {
        assert_eq!(
            subscription_url("https://Filters.Example.COM/list.txt"),
            Some("https://filters.example.com/list.txt".into())
        );
        assert_eq!(
            subscription_url("  https://example.com:443/a#frag  "),
            Some("https://example.com/a".into())
        );
        assert_eq!(
            subscription_url("https://example.com:8443/a"),
            Some("https://example.com:8443/a".into())
        );
        assert_eq!(
            subscription_url("https://example.com"),
            Some("https://example.com/".into())
        );
        assert_eq!(
            subscription_url("https://example.com?x=1"),
            Some("https://example.com/?x=1".into())
        );
        assert_eq!(subscription_url("http://example.com/list.txt"), None);
        assert_eq!(subscription_url("https://user@example.com/list.txt"), None);
        assert_eq!(subscription_url("https://user:pw@example.com/list.txt"), None);
        assert_eq!(subscription_url("example.com/list.txt"), None);
        assert_eq!(subscription_url(""), None);
    }

    #[test]
    fn comments_and_unsupported_lines() {
        let (rules, skipped) = convert_single(
            "[Adblock Plus 2.0]\n! A comment\n\nsupported\na.com##+js(something)\na.com#?#.procedural\na.com##p:has-text(Example)\na.com##^script\na.com#@#.slot\nthing$redirect=noop\nthing$csp=none\nthing$removeparam=x\nthing$header=x\nthing$domain=a.com|~b.com\n/x|y/\n/x{4}/\n/\\d+/\n/\\btrack/\ncafé",
        );
        assert_eq!(rules.len(), 1);
        assert_eq!(skipped, 15);
    }

    #[test]
    fn overall_cap_counts_rules_beyond_eight_chunks_as_skipped() {
        let exceptions = "@@allowed.js\n".repeat(149_999);
        let blocks = "pixel.js\n".repeat(10);
        let result = convert(&format!("{exceptions}{blocks}"));
        assert_eq!(result.chunks.len(), 8);
        assert!(result.chunks.iter().all(|chunk| chunk.len() == CHUNK_LIMIT));
        assert_eq!(result.count, 150_007);
        assert_eq!(result.skipped, 2);
    }

    #[test]
    fn large_input_splits_with_the_same_exceptions_in_each_chunk() {
        let head = "##.generic\n@@||generic.invalid^$generichide\nsite.invalid##.specific\n@@||elements.invalid^$elemhide\n@@safe.js$script\n@@||document.invalid^$document\n";
        let input = format!("{head}{}", "||ads.example.invalid^\n".repeat(150_001));
        let result = convert(&input);
        assert_eq!(result.skipped, 0);
        assert_eq!(result.count, 150_007);
        let sizes: Vec<usize> = result.chunks.iter().map(|chunk| chunk.len()).collect();
        assert_eq!(sizes, [150_000, 11]);
        let signatures: Vec<Vec<String>> = result
            .chunks
            .iter()
            .map(|chunk| {
                chunk
                    .iter()
                    .filter(|rule| action(rule) == "ignore-previous-rules")
                    .map(|rule| {
                        trigger(rule)["if-top-url"][0]
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| {
                                trigger(rule)["url-filter"].as_str().map(str::to_string)
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect();
        assert_eq!(signatures[0].len(), 4);
        assert_eq!(signatures[0], signatures[1]);
        let first_actions: Vec<&str> = result.chunks[0][..5].iter().map(action).collect();
        assert_eq!(
            first_actions,
            [
                "css-display-none",
                "ignore-previous-rules",
                "css-display-none",
                "ignore-previous-rules",
                "block"
            ]
        );
        let last_actions: Vec<&str> = result.chunks[1][..3].iter().map(action).collect();
        assert_eq!(
            last_actions,
            ["ignore-previous-rules", "ignore-previous-rules", "block"]
        );
    }
}
