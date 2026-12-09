//! Port of `Sources/Search/CaptivePortal.swift`: Wi-Fi that wants
//! a sign-in first. Off unless Settings turns it on
//! (`captive_portals`, Mac's `network.captivePortal`): while off
//! there is no watcher and no request. While on, a look is taken
//! only when the network changes, when a page fails the way such
//! a network makes it fail, when a certificate fails, and once
//! shortly after a page arrives while the sign-in bar is up.
//! Never on a timer.
//!
//! A look is two requests, to fixed addresses: Apple's plain page
//! (which says "Success") and `https://8.8.8.8/` (whose certificate
//! a gateway answering https itself gets wrong). Either showing a
//! gateway is a sign-in network; both getting through is online.
//! The requests themselves live in the app; this is their
//! classification and the portal's state.

use std::collections::HashSet;

/// Apple's own page, which says "Success".
pub const PLAIN_PROBE: &str = "http://captive.apple.com/hotspot-detect.html";
pub const EXPECTED_BODY: &str = "success";
/// Offered when the network says nothing about where its sign-in is.
pub const FALLBACK_URL: &str = "http://captive.apple.com/";
/// A network that answers every https address with a certificate
/// of its own shows here as a certificate that isn't Google's.
pub const SECURE_PROBE: &str = "https://8.8.8.8/";

/// How long a look stays fresh for the certificate question.
pub const FRESH_MS: u64 = 2000;
/// A new network is given a moment to settle before the look.
pub const SETTLE_MS: u64 = 1500;
/// After a page arrives under the bar, one more look.
pub const SOON_MS: u64 = 2000;

/// One leg of a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leg {
    /// The real answer came back.
    Clear,
    /// Sent to another host: a network sending you to sign in.
    Redirected(Option<String>),
    /// An answer a gateway or proxy gives.
    WrongAnswer,
    /// A certificate that isn't the site's.
    Intercepted,
    /// Timeout, refused, no route: nothing answered either way.
    Silent,
}

/// What a look comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Online,
    Portal {
        redirect: Option<String>,
        intercepted: bool,
    },
    Unreachable,
}

/// Two legs, one answer — `CaptivePortal.probe`'s order: a network
/// that redirects http says where its sign-in is; one that answers
/// https with its own certificate is reached at that same address;
/// http answered by something else is a gateway too. Either leg
/// getting cleanly through is online; nothing answered is a dead
/// network, not a sign-in.
pub fn combine(plain: &Leg, https: &Leg) -> Outcome {
    if let Leg::Redirected(url) = plain {
        return Outcome::Portal {
            redirect: url.clone(),
            intercepted: false,
        };
    }
    if matches!(https, Leg::Intercepted) {
        return Outcome::Portal {
            redirect: None,
            intercepted: true,
        };
    }
    if matches!(plain, Leg::WrongAnswer) {
        return Outcome::Portal {
            redirect: None,
            intercepted: false,
        };
    }
    if matches!(https, Leg::Clear) || matches!(plain, Leg::Clear) {
        return Outcome::Online;
    }
    Outcome::Unreachable
}

/// The plain leg's answer, once any same-host redirect has been
/// followed and a cross-host one ruled out (the app reports that
/// one as `Leg::Redirected` instead). With `expecting` the answer
/// must be the 200 that has the word in it.
pub fn classify_plain(status: Option<u16>, body_prefix: &[u8]) -> Leg {
    let Some(status) = status else {
        return Leg::WrongAnswer;
    };
    let body = String::from_utf8_lossy(body_prefix);
    if status == 200 && body.to_lowercase().contains(EXPECTED_BODY) {
        return Leg::Clear;
    }
    // 401, 403, 407 and 511 aren't anything Apple's page says: an
    // intermediary is. Another failure is that host having a bad
    // moment.
    if [200, 401, 403, 407, 511].contains(&status) {
        Leg::WrongAnswer
    } else {
        Leg::Silent
    }
}

/// The failures a sign-in network makes: a held or dropped
/// connection, a name that won't resolve, a certificate that
/// isn't the site's. Not "no such page". Port of
/// `looksLikeGateway` with the Linux error in place of the
/// NSURLError code.
pub fn looks_like_gateway(domain: &str, code: i32, message: &str) -> bool {
    if domain == "WebKitTLSErrors" {
        return true;
    }
    if crate::dns_retry::is_lookup_failure(domain, code, message) {
        return true;
    }
    let message = message.to_lowercase();
    [
        "timed out",
        "timeout",
        "could not connect",
        "can't connect",
        "connection refused",
        "connection closed",
        "network is unreachable",
        "no route to host",
        "network unreachable",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

/// What a page says when its certificate failure is a sign-in
/// network's, confirmed by a look (Dialogs on the Mac).
pub const WIFI_FAILURE: &str = "This Wi-Fi needs you to sign in first.";

/// A sign-in address worth opening: http or https, with a host.
/// Nothing else a network might name (a file, an app's own
/// scheme) is offered.
pub fn sign_in_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = authority
        .strip_prefix('[')
        .and_then(|inner| inner.split(']').next())
        .unwrap_or_else(|| authority.split(':').next().unwrap_or(authority));
    if host.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

/// Could a sign-in network be what put this certificate there?
/// Public names only: a router, a .local name or a bare hostname
/// on this network really is its own, and the sign-in's own name
/// is where you sign in (`portal_hosts` are the sign-in's names).
pub fn may_be_intercepted(host: &str, portal_hosts: &[String]) -> bool {
    let host = host.to_lowercase();
    if !host.contains('.') || is_portal_host(&host, portal_hosts) {
        return false;
    }
    // Addresses, of any kind: not names a gateway stands in for.
    if host.contains(':') || host.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    for suffix in [".local", ".lan", ".home", ".internal", ".localdomain", ".home.arpa"] {
        if host.ends_with(suffix) {
            return false;
        }
    }
    true
}

/// Is this the sign-in's own name: the one place a bad certificate
/// must still get the ordinary question, since that is where the
/// sign-in is?
pub fn is_portal_host(host: &str, portal_hosts: &[String]) -> bool {
    let host = host.to_lowercase();
    portal_hosts.iter().any(|known| known == &host)
}

/// What a path change asks of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathAction {
    /// Nothing: no network at all (and what was learned is
    /// forgotten), or the portal is off.
    Clear,
    /// Look once this long from now, forced.
    ProbeAfter(u64),
}

/// The sign-in network's state. The requests and timers live in
/// the app; this decides and remembers.
#[derive(Clone, Debug, Default)]
pub struct Portal {
    /// Switched on in Settings, and running.
    enabled: bool,
    /// Where to sign in, while a sign-in is wanted and the bar
    /// has not been put away. None hides the bar.
    portal_url: Option<String>,
    /// Behind a sign-in network right now, whether or not the
    /// bar is showing (it may have been put away).
    is_behind: bool,
    /// Where a tab opened from the bar first landed: the sign-in
    /// page worth offering again. In memory only.
    remembered: Option<String>,
    /// Tabs opened from the bar.
    opened_from_bar: HashSet<String>,
    /// A look is out.
    running: bool,
    /// When the last look finished.
    last_run_ms: u64,
    path_up: bool,
}

impl Portal {
    pub fn is_on(&self) -> bool {
        self.enabled
    }

    pub fn portal_url(&self) -> Option<&str> {
        self.portal_url.as_deref()
    }

    pub fn is_behind(&self) -> bool {
        self.is_behind
    }

    /// The sign-in's own names, for `may_be_intercepted`.
    pub fn portal_hosts(&self) -> Vec<String> {
        let mut hosts = Vec::new();
        for candidate in [
            self.portal_url.as_deref(),
            self.remembered.as_deref(),
            Some(FALLBACK_URL),
        ] {
            if let Some(host) = candidate.and_then(crate::prefs::host_of) {
                let host = host.to_lowercase();
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
        hosts
    }

    /// Switched on in Settings, and running. Returns whether the
    /// network is up, so the app can settle and look.
    pub fn set_enabled(&mut self, on: bool) -> bool {
        if on {
            self.enabled = true;
            self.path_up
        } else {
            self.enabled = false;
            self.running = false;
            self.remembered = None;
            self.opened_from_bar.clear();
            self.clear();
            false
        }
    }

    /// The network changed. Down is not a sign-in, and what was
    /// learned was about the network that has gone. Up (a new
    /// network, or the same one coming back) is when a sign-in
    /// appears: let the interface settle, then look.
    pub fn path_changed(&mut self, up: bool) -> PathAction {
        if !self.enabled {
            return PathAction::Clear;
        }
        self.path_up = up;
        if !up {
            self.remembered = None;
            self.clear();
            PathAction::Clear
        } else {
            PathAction::ProbeAfter(SETTLE_MS)
        }
    }

    /// Online, or no network at all: nothing to sign in to.
    pub fn clear(&mut self) {
        self.opened_from_bar.clear();
        self.is_behind = false;
        self.portal_url = None;
    }

    /// Put the bar away without leaving the network: not shown
    /// again until a look has got through once and the network
    /// has come back to wanting one.
    pub fn dismiss(&mut self) {
        self.portal_url = None;
    }

    /// What opening the login page opens.
    pub fn open_target(&self) -> String {
        self.portal_url
            .clone()
            .or_else(|| self.remembered.clone())
            .unwrap_or_else(|| FALLBACK_URL.to_string())
    }

    /// A tab opened from the bar.
    pub fn note_opened(&mut self, tab_id: &str) {
        self.opened_from_bar.insert(tab_id.to_string());
    }

    /// A page committed in a tab. If the bar sent that tab, where
    /// it landed is the sign-in page to offer again, for this
    /// network only.
    pub fn learn(&mut self, tab_id: &str, url: &str) {
        if !self.is_behind || !self.opened_from_bar.contains(tab_id) {
            return;
        }
        if let Some(url) = sign_in_url(url) {
            self.remembered = Some(url);
        }
    }

    /// Whether a look may go out now: one at a time, none within
    /// two seconds of the last unless forced, never while off or
    /// while no network is up.
    pub fn should_run(&self, force: bool, now_ms: u64) -> bool {
        if !self.enabled || !self.path_up || self.running {
            return false;
        }
        force || now_ms.saturating_sub(self.last_run_ms) >= FRESH_MS
    }

    /// A look is going out.
    pub fn begin_run(&mut self) {
        self.running = true;
    }

    /// For a page whose certificate has failed: is this Mac
    /// behind a sign-in network, as far as the last look knows?
    /// None when the last look is stale and a fresh one is owed.
    pub fn confirm_cached(&self, now_ms: u64) -> Option<bool> {
        if !self.enabled || !self.path_up {
            return Some(false);
        }
        if now_ms.saturating_sub(self.last_run_ms) < FRESH_MS && self.last_run_ms > 0 {
            Some(self.is_behind)
        } else {
            None
        }
    }

    /// A look came back. Returns whether this Mac is behind a
    /// sign-in network.
    pub fn apply(&mut self, outcome: Outcome, now_ms: u64) -> bool {
        self.running = false;
        self.last_run_ms = now_ms;
        if !self.enabled {
            return false;
        }
        match outcome {
            Outcome::Online => {
                self.clear();
                false
            }
            // Nothing answered either way: a dead network, not a
            // sign-in. What was known stays as it is.
            Outcome::Unreachable => self.is_behind,
            Outcome::Portal {
                redirect,
                intercepted,
            } => {
                let was_behind = self.is_behind;
                self.is_behind = true;
                // Where the network pointed; else where an
                // earlier sign-in landed on this network; else,
                // for one that answers https itself, that same
                // address; else Apple's. Only brought back up
                // when the network is new to us: put away with
                // the button stays put until a look has got
                // through in between.
                if !was_behind || self.portal_url.is_some() {
                    let fallback = if intercepted {
                        SECURE_PROBE
                    } else {
                        FALLBACK_URL
                    };
                    self.portal_url = redirect
                        .and_then(|url| sign_in_url(&url))
                        .or_else(|| self.remembered.clone())
                        .or_else(|| Some(fallback.to_string()));
                }
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_says_where_the_sign_in_is() {
        let plain = Leg::Redirected(Some("http://gateway.example/login".into()));
        assert_eq!(
            combine(&plain, &Leg::Clear),
            Outcome::Portal {
                redirect: Some("http://gateway.example/login".into()),
                intercepted: false
            }
        );
    }

    #[test]
    fn a_wrong_https_certificate_is_a_sign_in_network() {
        assert_eq!(
            combine(&Leg::Clear, &Leg::Intercepted),
            Outcome::Portal {
                redirect: None,
                intercepted: true
            }
        );
    }

    #[test]
    fn http_answered_by_something_else_is_a_gateway() {
        assert_eq!(
            combine(&Leg::WrongAnswer, &Leg::Clear),
            Outcome::Portal {
                redirect: None,
                intercepted: false
            }
        );
        // 511 from a proxy, Apple's page nowhere in it.
        assert_eq!(classify_plain(Some(511), b"auth required"), Leg::WrongAnswer);
        assert_eq!(classify_plain(Some(407), b""), Leg::WrongAnswer);
        assert_eq!(classify_plain(Some(200), b"hotspot login"), Leg::WrongAnswer);
    }

    #[test]
    fn both_legs_through_is_online() {
        assert_eq!(combine(&Leg::Clear, &Leg::Clear), Outcome::Online);
        assert_eq!(combine(&Leg::Silent, &Leg::Clear), Outcome::Online);
        assert_eq!(classify_plain(Some(200), b"<HTML><TITLE>Success</TITLE>"), Leg::Clear);
    }

    #[test]
    fn nothing_answered_is_unreachable_not_a_sign_in() {
        assert_eq!(
            combine(&Leg::Silent, &Leg::Silent),
            Outcome::Unreachable
        );
        // A 404 from that host is its bad moment, not a gateway.
        assert_eq!(classify_plain(Some(404), b"nope"), Leg::Silent);
        assert_eq!(classify_plain(None, b""), Leg::WrongAnswer);
    }

    #[test]
    fn a_redirect_beats_everything() {
        let plain = Leg::Redirected(None);
        assert!(matches!(
            combine(&plain, &Leg::Intercepted),
            Outcome::Portal { intercepted: false, .. }
        ));
    }

    #[test]
    fn gateway_failures_are_the_ones_a_sign_in_network_makes() {
        assert!(looks_like_gateway("WebKitTLSErrors", 0, "Certificate is not trusted"));
        assert!(looks_like_gateway(
            "g-resolver-error-quark",
            0,
            "Error resolving \"x\": Name or service not known"
        ));
        assert!(looks_like_gateway(
            "WebKitNetworkError",
            300,
            "Could not connect to https://example.com: Connection refused"
        ));
        assert!(looks_like_gateway("SoupNetworkError", 5, "Connection timed out"));
        // No such page is not a gateway.
        assert!(!looks_like_gateway("WebKitNetworkError", 399, "The server returned 404"));
    }

    #[test]
    fn only_public_names_may_be_intercepted() {
        let portal_hosts = vec!["gateway.example".to_string()];
        assert!(may_be_intercepted("google.com", &portal_hosts));
        assert!(may_be_intercepted("sub.example.co.uk", &[]));
        // The sign-in's own name still gets the ordinary question.
        assert!(!may_be_intercepted("gateway.example", &portal_hosts));
        // Private names really are their own.
        assert!(!may_be_intercepted("router.local", &[]));
        assert!(!may_be_intercepted("nas.home.arpa", &[]));
        assert!(!may_be_intercepted("printer", &[]));
        // Addresses are not names a gateway stands in for.
        assert!(!may_be_intercepted("192.168.1.1", &[]));
        assert!(!may_be_intercepted("[::1]", &[]));
    }

    #[test]
    fn only_web_addresses_are_offered() {
        assert_eq!(
            sign_in_url("http://gateway.example/login"),
            Some("http://gateway.example/login".into())
        );
        assert_eq!(sign_in_url("file:///etc/passwd"), None);
        assert_eq!(sign_in_url("about:blank"), None);
        assert_eq!(sign_in_url("example.com/login"), None);
    }

    #[test]
    fn the_bar_comes_up_once_and_stays_put_when_put_away() {
        let mut portal = Portal::default();
        portal.set_enabled(true);
        portal.path_changed(true);
        assert!(portal.apply(
            Outcome::Portal {
                redirect: Some("http://gateway.example/login".into()),
                intercepted: false
            },
            1000
        ));
        assert_eq!(portal.portal_url(), Some("http://gateway.example/login"));
        // Put away: still behind, bar gone.
        portal.dismiss();
        assert!(portal.is_behind());
        assert_eq!(portal.portal_url(), None);
        // Another portal answer does not bring it back.
        portal.apply(
            Outcome::Portal {
                redirect: None,
                intercepted: true
            },
            5000
        );
        assert_eq!(portal.portal_url(), None);
        // A look gets through: a new sign-in network brings it up.
        portal.apply(Outcome::Online, 9000);
        assert!(!portal.is_behind());
        portal.apply(
            Outcome::Portal {
                redirect: None,
                intercepted: true
            },
            12000
        );
        assert_eq!(portal.portal_url(), Some(SECURE_PROBE));
    }

    #[test]
    fn a_dead_network_keeps_what_was_known() {
        let mut portal = Portal::default();
        portal.set_enabled(true);
        portal.path_changed(true);
        portal.apply(
            Outcome::Portal {
                redirect: None,
                intercepted: false
            },
            1000
        );
        assert!(portal.apply(Outcome::Unreachable, 4000));
        assert!(portal.is_behind());
        assert_eq!(portal.portal_url(), Some(FALLBACK_URL));
    }

    #[test]
    fn no_network_forgets_the_sign_in() {
        let mut portal = Portal::default();
        portal.set_enabled(true);
        portal.path_changed(true);
        portal.apply(
            Outcome::Portal {
                redirect: Some("http://gateway.example/".into()),
                intercepted: false
            },
            1000
        );
        portal.note_opened("tab-1");
        portal.learn("tab-1", "http://gateway.example/welcome");
        assert_eq!(portal.open_target(), "http://gateway.example/");
        assert_eq!(portal.path_changed(false), PathAction::Clear);
        assert!(!portal.is_behind());
        assert_eq!(portal.portal_url(), None);
        // The remembered landing went with the network.
        assert_eq!(portal.open_target(), FALLBACK_URL);
    }

    #[test]
    fn looks_are_coalesced_and_kept_fresh() {
        let mut portal = Portal::default();
        // Off: never.
        assert!(!portal.should_run(true, 10_000));
        portal.set_enabled(true);
        // No path up yet.
        assert!(!portal.should_run(true, 10_000));
        portal.path_changed(true);
        // New network: forced looks go, plain ones need freshness.
        assert!(portal.should_run(true, 10_000));
        assert!(portal.should_run(false, 10_000));
        portal.begin_run();
        // One at a time.
        assert!(!portal.should_run(true, 10_500));
        portal.apply(Outcome::Online, 11_000);
        // Within two seconds of the last look, unforced waits.
        assert!(!portal.should_run(false, 12_000));
        assert!(portal.should_run(false, 13_500));
        assert!(portal.should_run(true, 12_000));
        // confirm_cached agrees.
        assert_eq!(portal.confirm_cached(12_000), Some(false));
        assert_eq!(portal.confirm_cached(20_000), None);
    }

    #[test]
    fn a_bar_tab_landing_is_remembered() {
        let mut portal = Portal::default();
        portal.set_enabled(true);
        portal.path_changed(true);
        portal.apply(
            Outcome::Portal {
                redirect: Some("http://gateway.example/".into()),
                intercepted: false
            },
            1000
        );
        portal.note_opened("tab-1");
        portal.learn("tab-1", "http://gateway.example/welcome");
        assert_eq!(portal.open_target(), "http://gateway.example/");
        // A tab the bar did not send teaches nothing.
        portal.learn("tab-2", "http://elsewhere.example/");
        assert_eq!(portal.open_target(), "http://gateway.example/");
        // Nor does a non-web landing.
        portal.learn("tab-1", "about:blank");
        assert_eq!(portal.open_target(), "http://gateway.example/");
    }
}
