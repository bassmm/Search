//! Port of `Sources/Search/Shield.swift`'s built-in list, plus
//! `SoundCloudAds.swift` and the network rules of
//! `YouTubeAds.swift`: the third-party domains whose only job is
//! to watch or to sell, the few slots that are reliably an
//! advertisement and nothing else, and the site-scoped rules.
//! WebKitGTK compiles the same JSON through its user content
//! filter store, so the shape carries over unchanged.
//!
//! The YouTube page scripts (`YouTubeAds.page`/`skipper`) are
//! injected by the app, not compiled here; the user's own lists
//! are `FilterRules`' conversion, also the app's to compile.

/// Third parties whose only job is to watch or to sell.
/// First-party requests are untouched: a site's own scripts are
/// the site.
const UNWANTED: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "googletagservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "amazon-adsystem.com",
    "adnxs.com",
    "adsrvr.org",
    "criteo.com",
    "criteo.net",
    "taboola.com",
    "outbrain.com",
    "rubiconproject.com",
    "pubmatic.com",
    "openx.net",
    "casalemedia.com",
    "smartadserver.com",
    "sharethrough.com",
    "indexww.com",
    "bidswitch.net",
    "33across.com",
    "teads.tv",
    "moatads.com",
    "adroll.com",
    "scorecardresearch.com",
    "quantserve.com",
    "chartbeat.com",
    "hotjar.com",
    "mouseflow.com",
    "fullstory.com",
    "clarity.ms",
    "mixpanel.com",
    "amplitude.com",
    "segment.com",
    "segment.io",
    "branch.io",
    "appsflyer.com",
    "adjust.com",
    "analytics.tiktok.com",
    "connect.facebook.net",
    "ads-twitter.com",
    "analytics.twitter.com",
    // Playwire's ad stack and the scripts that come with it to
    // bring ads back past a blocker, or to see one
    // (albumoftheyear.org): each a whole-domain block in
    // EasyList, as the beacon is in EasyPrivacy.
    "intergient.com",
    "btloader.com",
    "ad-delivery.net",
    "mentorsticks.com",
    "dns-finder.com",
    "confiant-integrations.net",
    "cloudflareinsights.com",
    // RaiPlay's display and video ads (ad.sxp.smartclip.net,
    // drawn in its s7p_ frames) and Nielsen's audience
    // measurement: a whole-domain block in EasyList and
    // EasyPrivacy respectively.
    "smartclip.net",
    "imrworldwide.com",
];

/// The few slots that are reliably an advertisement and nothing
/// else. Kept deliberately short — a generous cosmetic list is
/// how a blocker starts eating the page it was meant to clean.
///
/// The second half are the boxes a site keeps open for the ad
/// while it loads: with the ad blocked they stay, empty, a
/// banner's height of nothing (#159). Each is a whole class
/// name from EasyList's generic hiding list, matched as a
/// whole word: an element whose class is `ad-slot` goes, one
/// whose class merely contains "ad" stays.
const SLOTS: &[&str] = &[
    ".adsbygoogle",
    "ins.adsbygoogle",
    "[id^=\"google_ads_\"]",
    "[id^=\"div-gpt-ad\"]",
    "[id^=\"taboola-\"]",
    "#taboola-below-article",
    "iframe[src*=\"doubleclick.net\"]",
    "iframe[src*=\"googlesyndication\"]",
    "iframe[src*=\"amazon-adsystem\"]",
    ".ad-slot",
    ".ad-slot-container",
    ".top-banner-ad-container",
    ".ad-leaderboard",
    ".ad-billboard",
    ".ad-giga",
    ".ad-mpu",
    ".ad-mrec",
    ".ad-unit",
    ".adunit",
    ".adslot",
    ".dfp-ad",
    ".gpt-ad",
    ".w_ad",
];

/// Slots with names too plain, or too much a site's own, to
/// hide everywhere — AS and El País call theirs just `.ad` —
/// hidden only on the sites EasyList's own site rules hide
/// them on.
const SLOTS_BY_SITE: &[(&[&str], &str)] = &[
    (&["*as.com", "*elpais.com"], ".ad"),
    (&["*theguardian.com"], ".top-fronts-banner-ad-container"),
    (
        &["*independent.co.uk", "*the-independent.com"],
        "#billboard-wrapper",
    ),
    (&["*cnn.com"], ".ad-slot-header__wrapper"),
    (
        &["*albumoftheyear.org"],
        ".headerAd, .homePageAdSquare",
    ),
];

/// Reddit's own promoted posts: custom elements the page puts
/// straight in its light DOM (the feed, a post's comments, the
/// sidebar), so a plain hiding rule reaches them. Only
/// reddit.com; a normal post is a `shreddit-post`, never one
/// of these.
const REDDIT: &[&str] = &[
    "shreddit-ad-post",
    "shreddit-comments-page-ad",
    "shreddit-sidebar-ad",
    "shreddit-dynamic-ad-link",
    "comment-tree-ad",
    ".promotedlink",
];

/// YouTube's ad report paths (YouTubeAds.paths): where its
/// player reports ads and fetches them, never the video.
const YOUTUBE_PATHS: &[&str] = &[
    "/api/stats/ads",
    "/pagead/",
    "/ptracking",
    "/get_midroll_info",
    "/youtubei/v1/player/ad_break",
    "/pcs/activeview",
];

/// The ads YouTube puts in its own pages rather than in the
/// player (#1460): each a custom element YouTube only uses for
/// an ad, matched by name, so a regular video tile never is.
const YOUTUBE_TILES: &[&str] = &[
    "ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer)",
    "ytd-rich-item-renderer:has(ytd-ad-slot-renderer)",
    "ytd-rich-section-renderer:has(> #content > ytd-statement-banner-renderer)",
    "ytd-ad-slot-renderer",
    "ytd-in-feed-ad-layout-renderer",
    "ytd-display-ad-renderer",
    "ytd-promoted-sparkles-web-renderer",
    "ytd-promoted-video-renderer",
    "ytd-compact-promoted-video-renderer",
    "ytd-search-pyv-renderer",
    "ytd-banner-promo-renderer",
    "ytd-statement-banner-renderer",
    "ytd-video-masthead-ad-v3-renderer",
    "#masthead-ad",
    "ytd-companion-slot-renderer",
    "ytd-action-companion-ad-renderer",
    "ytd-player-legacy-desktop-watch-ads-renderer",
    // m.youtube.com's names for the same.
    "ytm-rich-item-renderer:has(> ad-slot-renderer)",
    "ad-slot-renderer",
    "ytm-promoted-sparkles-web-renderer",
    "ytm-companion-ad-renderer",
];

/// SoundCloud's audio ads endpoint (SoundCloudAds.audioAds),
/// and nothing else of the API.
const SOUNDCLOUD_AUDIO_ADS: &str = "^https?://api-v2\\.soundcloud\\.com(:[0-9]+)?/audio-ads";

/// A whole third-party domain, word-boundary anchored at the
/// host's end: WebKit's canonical HTTP URLs end the host with
/// a port or a slash.
pub fn network_filter(domain: &str) -> String {
    let escaped = domain.replace('.', "\\.");
    format!("^https?://([^/]+\\.)?{escaped}[:/]")
}

fn block(filter: &str) -> serde_json::Value {
    serde_json::json!({
        "trigger": { "url-filter": filter },
        "action": { "type": "block" },
    })
}

fn block_scoped(filter: &str, domains: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "trigger": { "url-filter": filter, "if-domain": domains },
        "action": { "type": "block" },
    })
}

fn hide(selector: &str, domains: Option<&[&str]>) -> serde_json::Value {
    let mut trigger = serde_json::json!({ "url-filter": ".*" });
    if let Some(domains) = domains {
        trigger["if-domain"] = serde_json::json!(domains);
    }
    serde_json::json!({
        "trigger": trigger,
        "action": { "type": "css-display-none", "selector": selector },
    })
}

/// The built-in list as a WebKit content-rule list, in
/// `Shield.compile()`'s order: the watcher domains, the slots,
/// YouTube's reports, SoundCloud's ads, the site-scoped slots,
/// Reddit.
pub fn default_rules_json() -> String {
    let mut rules: Vec<serde_json::Value> = UNWANTED
        .iter()
        .map(|domain| {
            serde_json::json!({
                "trigger": {
                    "url-filter": network_filter(domain),
                    "load-type": ["third-party"],
                },
                "action": { "type": "block" },
            })
        })
        .collect();
    rules.push(hide(&SLOTS.join(", "), None));

    // YouTube's ad reports and ad paths (YouTubeAds.rules).
    for path in YOUTUBE_PATHS {
        let escaped = path.replace('.', "\\.");
        rules.push(block(&format!(
            "^https?://([^/]+\\.)?youtube\\.com{escaped}"
        )));
    }
    // The player's quality reports for an ad, never the video's own.
    rules.push(block(
        "^https?://([^/]+\\.)?youtube\\.com/api/stats/qoe\\?.*adformat=",
    ));
    // Google's own ad paths and the video ads SDK, only from
    // YouTube's pages: other sites' players may need the SDK to
    // play at all.
    let youtube_sites = ["*youtube.com", "*youtube-nocookie.com"];
    for filter in [
        "^https?://([^/]+\\.)?google\\.com/pagead/",
        "^https?://imasdk\\.googleapis\\.com/",
    ] {
        rules.push(block_scoped(filter, &youtube_sites));
    }
    // YouTube's own blocker test, a one-line script that sets
    // google_ad_status: let through on YouTube's pages only.
    rules.push(serde_json::json!({
        "trigger": {
            "url-filter": "^https?://static\\.doubleclick\\.net/instream/ad_status\\.js",
            "if-domain": youtube_sites,
        },
        "action": { "type": "ignore-previous-rules" },
    }));
    // The sponsored tiles and banners in YouTube's own pages.
    rules.push(hide(
        &YOUTUBE_TILES.join(", "),
        Some(&["*youtube.com"]),
    ));

    // SoundCloud's audio ads and banner boxes (SoundCloudAds).
    let soundcloud_sites = ["*soundcloud.com"];
    rules.push(block(SOUNDCLOUD_AUDIO_ADS));
    for domain in ["adswizz.com", "htlbid.com"] {
        let filter = network_filter(domain);
        rules.push(block_scoped(&filter, &soundcloud_sites));
    }
    rules.push(hide(".bannerAd", Some(&soundcloud_sites)));

    for (sites, selector) in SLOTS_BY_SITE {
        rules.push(hide(selector, Some(sites)));
    }

    rules.push(hide(&REDDIT.join(", "), Some(&["*reddit.com"])));

    serde_json::to_string(&rules).unwrap_or_else(|_| "[]".to_string())
}

/// Sites Shield is off for — the ones it broke. A dotted site
/// covers its subdomains; a single-label host is paused
/// exactly, never as a suffix (`Shield.matches`).
pub fn is_paused(paused: &[String], host: &str) -> bool {
    let host = host
        .to_lowercase()
        .trim_matches('.')
        .to_string();
    paused.iter().any(|site| {
        if host == *site {
            return true;
        }
        site.contains('.') && host.ends_with(&format!(".{site}"))
    })
}

/// Pause a site, or resume it (`Shield.pause`).
pub fn pause(paused: &mut Vec<String>, host: &str, off: bool) {
    if off {
        if !paused.iter().any(|site| site == host) {
            paused.push(host.to_string());
        }
    } else {
        paused.retain(|site| site != host);
    }
}

/// Resume blocking on a host and everything under the paused
/// sites that cover it (`Shield.resumeBlocking(on:)`).
pub fn resume_on(paused: &mut Vec<String>, host: &str) {
    paused.retain(|site| !is_paused(std::slice::from_ref(site), host));
}

/// A site written any way a person writes it, as the host to
/// pause: `SiteAccess.host(from:)` in ExtensionSiteAccess.swift.
pub fn normalized_host(text: &str) -> Option<String> {
    let mut text = text.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    if !text.contains("://") {
        text = format!("http://{text}");
    }
    let authority = text
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&text)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let mut host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or(inner)
    } else {
        authority.split(':').next().unwrap_or(authority)
    }
    .to_string();
    if let Some(stripped) = host.strip_prefix("*.") {
        host = stripped.to_string();
    }
    while host.ends_with('.') {
        host.pop();
    }
    if let Some(rest) = host.strip_prefix("www.") {
        if rest.contains('.') {
            host = rest.to_string();
        }
    }
    if host.is_empty()
        || host.starts_with('.')
        || host.contains("..")
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return None;
    }
    Some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_rules_are_valid_and_complete_in_shape() {
        let parsed: serde_json::Value =
            serde_json::from_str(&default_rules_json()).expect("valid JSON");
        let rules = parsed.as_array().expect("a list of rules");
        // Every watcher domain, the generic slots, YouTube's
        // reports, SoundCloud's ads, the site slots, Reddit.
        assert_eq!(
            rules.len(),
            UNWANTED.len() + 1 + 11 + 4 + SLOTS_BY_SITE.len() + 1
        );
        for rule in rules {
            assert!(rule["trigger"]["url-filter"].is_string(), "{rule}");
            assert!(rule["action"]["type"].is_string(), "{rule}");
        }
        // Third-party watcher domains take the anchored shape.
        let doubleclick = &rules[0];
        assert_eq!(UNWANTED[0], "doubleclick.net");
        assert_eq!(
            doubleclick["trigger"]["url-filter"],
            "^https?://([^/]+\\.)?doubleclick\\.net[:/]"
        );
        assert_eq!(doubleclick["trigger"]["load-type"][0], "third-party");
        // The generic slots ride one cosmetic rule.
        let slots_rule = rules
            .iter()
            .find(|rule| rule["action"]["type"] == "css-display-none")
            .expect("a cosmetic rule");
        assert!(slots_rule["action"]["selector"]
            .as_str()
            .unwrap()
            .contains(".adsbygoogle"));
        assert!(slots_rule["trigger"].get("if-domain").is_none());
        // SoundCloud's audio ads are blocked everywhere.
        assert!(rules.iter().any(|rule| {
            rule["trigger"]["url-filter"] == SOUNDCLOUD_AUDIO_ADS
                && rule["action"]["type"] == "block"
        }));
        // Reddit's promoted posts hide on reddit.com alone.
        assert!(rules.iter().any(|rule| {
            rule["action"]["selector"]
                .as_str()
                .map(|sel| sel.contains("shreddit-ad-post"))
                .unwrap_or(false)
                && rule["trigger"]["if-domain"][0] == "*reddit.com"
        }));
    }

    #[test]
    fn a_dotted_pause_covers_subdomains_a_bare_one_does_not() {
        let paused = vec!["example.com".to_string(), "printer".to_string()];
        assert!(is_paused(&paused, "example.com"));
        assert!(is_paused(&paused, "NEWS.Example.COM"));
        assert!(is_paused(&paused, "printer"));
        assert!(!is_paused(&paused, "notexample.com"));
        assert!(!is_paused(&paused, "myprinter"));
        assert!(!is_paused(&paused, "example.com.evil.com"));
    }

    #[test]
    fn resume_on_clears_every_site_covering_the_host() {
        let mut paused = vec![
            "example.com".to_string(),
            "news.example.com".to_string(),
            "other.com".to_string(),
        ];
        resume_on(&mut paused, "news.example.com");
        assert_eq!(paused, vec!["other.com".to_string()]);
        pause(&mut paused, "other.com", true);
        assert_eq!(paused.len(), 1);
        pause(&mut paused, "other.com", false);
        assert!(paused.is_empty());
    }

    #[test]
    fn a_site_written_any_way_normalizes() {
        assert_eq!(normalized_host("example.com"), Some("example.com".into()));
        assert_eq!(
            normalized_host("  HTTPS://WWW.Example.COM/path "),
            Some("example.com".into())
        );
        assert_eq!(normalized_host("*.eff.org"), Some("eff.org".into()));
        assert_eq!(normalized_host("example.com."), Some("example.com".into()));
        // www. comes off only when a dot remains.
        assert_eq!(normalized_host("www.localhost"), Some("www.localhost".into()));
        assert_eq!(normalized_host(""), None);
        assert_eq!(normalized_host("not a host!"), None);
        assert_eq!(normalized_host(".example.com"), None);
    }
}
