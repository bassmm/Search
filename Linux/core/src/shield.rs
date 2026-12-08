//! The ad and tracker blocker rules, as a WebKit content-rule list.
//!
//! WebKitGTK compiles the same JSON format as WebKit through its
//! user content filter store, so the Mac app's `Shield.swift` output
//! shape carries over. The Mac build compiles full EasyList and
//! EasyPrivacy lists at launch; this starter list blocks the tracker
//! domains every list starts with, and fetching the full lists is
//! the next step. Per-site pauses (`unless-domain`) arrive with
//! Settings.

/// Tracker and ad-network host fragments the starter list blocks.
/// Each becomes one `url-filter`, so subdomains are covered.
const BLOCKED_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "connect.facebook.net",
    "facebook.com/tr",
    "analytics.twitter.com",
    "ads-twitter.com",
    "scorecardresearch.com",
    "quantserve.com",
    "mathtag.com",
    "criteo.com",
    "taboola.com",
    "outbrain.com",
    "amazon-adsystem.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    "ads.yahoo.com",
    "adnxs.com",
];

pub fn default_rules_json() -> String {
    let rules: Vec<serde_json::Value> = BLOCKED_HOSTS
        .iter()
        .map(|host| {
            serde_json::json!({
                "trigger": { "url-filter": host },
                "action": { "type": "block" },
            })
        })
        .collect();
    serde_json::to_string(&rules).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_rules_are_valid_block_rules() {
        let parsed: serde_json::Value =
            serde_json::from_str(&default_rules_json()).expect("valid JSON");
        let rules = parsed.as_array().expect("a list of rules");
        assert_eq!(rules.len(), BLOCKED_HOSTS.len());
        for rule in rules {
            assert_eq!(rule["action"]["type"], "block");
            assert!(rule["trigger"]["url-filter"].as_str().is_some());
        }
        assert!(rules
            .iter()
            .any(|rule| rule["trigger"]["url-filter"] == "doubleclick.net"));
    }
}
