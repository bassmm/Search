//! Port of `Sources/Search/DNSRetry.swift`: a page whose name could
//! not be looked up is asked for again by itself (1 s, 3 s, 8 s)
//! while its tab is in sight, at once when the network changes, and
//! as the tab is looked at when it was out of sight. What WebKit
//! says on Linux is coarser than NSURLError codes — a
//! `WebKitNetworkError` with a message from the resolver — so the
//! lookup failure is told by the message (see `is_lookup_failure`).
//!
//! The timers and reloads live in the app; this is the policy and
//! the per-tab state, so both can be tested without a web view.

use crate::design::Palette;

/// The waits before each try, the first after one second.
pub const DELAYS_MS: [u64; 3] = [1000, 3000, 8000];

/// What the page says while it is trying again, and once it has
/// stopped. The second line is a hint, drawn smaller (see Trouble).
pub const TRYING: &str = "Couldn't find this site. Trying again…";
pub const GAVE_UP: &str = "Couldn't find this site.\nCheck the address or your connection.";

/// The wait before the next try, when `done` have been made; nil
/// once they are used up.
pub fn delay_after(done: usize) -> Option<u64> {
    DELAYS_MS.get(done).copied()
}

/// The site's name couldn't be looked up. WebKitGTK reports a
/// `WebKitNetworkError` (TRANSPORT 300 or the generic FAILED 399)
/// whose message is the resolver's: 'Error resolving "host": Name
/// or service not known', or a temporary failure while the network
/// is still coming up.
pub fn is_lookup_failure(domain: &str, code: i32, message: &str) -> bool {
    // WebKitGTK hands the load failure through as the resolver's
    // own error ("g-resolver-error-quark", code 0) on this build;
    // older paths wrap it as a WebKitNetworkError TRANSPORT.
    let shaped = (domain == "WebKitNetworkError" && (code == 300 || code == 399))
        || domain == "g-resolver-error-quark";
    shaped && lookup_message(message)
}

fn lookup_message(message: &str) -> bool {
    let message = message.to_lowercase();
    [
        "name or service not known",
        "temporary failure in name resolution",
        "name resolution failed",
        "failed to resolve",
        "could not resolve",
        "cannot resolve",
        "name not found",
        "nodename nor servname",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

/// A load the user (or another navigation) cancelled: not a failure
/// to show, and never one to retry.
pub fn is_cancelled(domain: &str, code: i32) -> bool {
    // A frame load interrupted by a newer navigation, or by the
    // load becoming a download, is not a failure to show.
    (domain == "WebKitNetworkError" && code == 302)
        || (domain == "WebKitPolicyError" && code == 102)
}

/// What a failed page says, for the failures that are not lookup
/// failures (the lookup ones are DNSRetry's to say). Port of
/// `Browser.message(for:)` with the Linux error in place of the
/// NSURLError code.
pub fn message_for(domain: &str, code: i32, message: &str) -> &'static str {
    if is_lookup_failure(domain, code, message) {
        return GAVE_UP;
    }
    let message = message.to_lowercase();
    if domain == "WebKitTLSErrors" {
        return "The connection isn't secure.";
    }
    if message.contains("timed out") || message.contains("timeout") {
        return "The site took too long to answer.";
    }
    if message.contains("could not connect")
        || message.contains("can't connect")
        || message.contains("connection refused")
    {
        return "The site refused the connection.";
    }
    if message.contains("network is unreachable")
        || message.contains("no route to host")
        || message.contains("network unreachable")
    {
        return "No connection.";
    }
    "The page didn't load."
}

fn scheme_of(url: &str) -> Option<String> {
    let (scheme, _) = url.split_once("://")?;
    Some(scheme.to_lowercase())
}

fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = if let Some(end) = authority.find(']') {
        &authority[..=end]
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

/// Whether a page that failed on its lookup may be asked for again
/// by itself. Only a plain GET of a web address, never a form sent
/// or sent again, whatever its method: asking again would send it
/// again. Not a name with no dot in it, which the field never takes
/// for a site and only reaches as a link to a machine on some
/// network. And not an address typed without a scheme that you
/// didn't pick from the list or have finished for you (`guessed`),
/// to a site you have never been to (`known`): "gogle.cmo" is a
/// typo, not a site that is down.
pub fn may_retry(
    url: &str,
    method: Option<&str>,
    form: bool,
    guessed: bool,
    known: bool,
) -> bool {
    match scheme_of(url).as_deref() {
        Some("http") | Some("https") => {}
        _ => return false,
    }
    let Some(host) = host_of(url) else {
        return false;
    };
    let labels: Vec<&str> = host.split('.').filter(|part| !part.is_empty()).collect();
    if labels.len() < 2 {
        return false;
    }
    let method = method.unwrap_or("GET").to_uppercase();
    if !(method == "GET" || method == "HEAD") || form {
        return false;
    }
    !guessed || known
}

/// What a failure leaves pending: the wait before the next try, the
/// tab needing to be looked at, or the tries used up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    Wait(u64),
    Sight,
    GaveUp,
}

/// What firing a pending try comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fire {
    /// Ask for the page again now.
    Reload,
    /// Out of sight: it goes as the tab is looked at.
    WaitSight,
    /// Nothing was waiting.
    Idle,
}

/// A tab's tries at a page that failed on its lookup. One per tab.
#[derive(Clone, Debug, Default)]
pub struct Retry {
    /// The page being tried, and how many tries it has had.
    url: Option<String>,
    done: usize,
    /// Whether this page may be tried at all, judged when it first
    /// failed.
    eligible: bool,
    /// The try waiting for its time to come (the app holds the
    /// timer).
    timer_armed: bool,
    /// Out of sight when its time came: it goes as the tab is
    /// looked at.
    waiting_for_sight: bool,
    /// The last page the tab's own frame was let go to, and how:
    /// (url, method, form submitted).
    asked: Option<(String, Option<String>, bool)>,
    /// The host of an address typed without a scheme, sent as the
    /// field guessed it.
    guessed_host: Option<String>,
}

impl Retry {
    /// The page being tried, if any.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Tries made at the page in hand.
    pub fn done(&self) -> usize {
        self.done
    }

    /// Whether the try in hand is still under way: waiting for its
    /// time or for the tab to be looked at.
    pub fn pending(&self) -> bool {
        self.timer_armed || self.waiting_for_sight
    }

    /// Whether a try waits for the tab to be looked at.
    pub fn waiting_for_sight(&self) -> bool {
        self.waiting_for_sight
    }

    /// Whether a try is counting down its wait.
    pub fn timer_armed(&self) -> bool {
        self.timer_armed
    }

    /// The app's timer for this try is gone (fired by hand, or
    /// superseded): the try is no longer counting down.
    pub fn disarm(&mut self) {
        self.timer_armed = false;
    }

    /// A page the tab's frame is going to (the policy answer).
    /// Going anywhere but the page being tried ends the tries.
    pub fn going_to(&mut self, url: &str, method: Option<&str>, form: bool) {
        self.asked = Some((url.to_string(), method.map(str::to_string), form));
        if let Some(guessed) = &self.guessed_host {
            if host_of(url).as_deref() != Some(guessed.as_str()) {
                self.guessed_host = None;
            }
        }
        if let Some(tried) = &self.url {
            if tried != url {
                self.stop();
            }
        }
    }

    /// The field sent the tab to an address it made from what was
    /// typed.
    pub fn typed_guess(&mut self, url: &str) {
        self.guessed_host = host_of(url);
    }

    /// The page at `url` failed on its lookup. What the page should
    /// say, and what is left pending. `known` answers whether a
    /// host has been visited before (only asked for a guess).
    pub fn failed(
        &mut self,
        url: &str,
        known: &dyn Fn(&str) -> bool,
        in_sight: bool,
    ) -> (&'static str, Failed) {
        if self.url.as_deref() == Some(url) {
            // The same page again: a try that didn't work, or Try
            // again.
        } else {
            self.stop();
            self.url = Some(url.to_string());
            self.done = 0;
            let ask = self
                .asked
                .as_ref()
                .filter(|(asked_url, _, _)| asked_url == url);
            let guess = match (&self.guessed_host, host_of(url)) {
                (Some(guessed), Some(host)) => guessed == &host,
                _ => false,
            };
            let known = if guess {
                known(&host_of(url).unwrap_or_default())
            } else {
                true
            };
            self.eligible = may_retry(
                url,
                ask.and_then(|(_, method, _)| method.as_deref()),
                ask.map(|(_, _, form)| *form).unwrap_or(false),
                guess,
                known,
            );
        }
        self.timer_armed = false;
        let wait = if self.eligible {
            delay_after(self.done)
        } else {
            None
        };
        match wait {
            None => {
                self.waiting_for_sight = false;
                (GAVE_UP, Failed::GaveUp)
            }
            Some(wait) if in_sight => {
                self.timer_armed = true;
                (TRYING, Failed::Wait(wait))
            }
            Some(_) => {
                self.waiting_for_sight = true;
                (TRYING, Failed::Sight)
            }
        }
    }

    /// Nothing more to try: a page came, or the tab went elsewhere.
    pub fn stop(&mut self) {
        self.timer_armed = false;
        self.waiting_for_sight = false;
        self.url = None;
        self.eligible = false;
        self.done = 0;
    }

    /// The time has come, the tab was looked at, or the network
    /// changed.
    pub fn fire(&mut self, in_sight: bool) -> Fire {
        // Only a try that was waiting: not one given up, nor one
        // made.
        if !self.pending() {
            return Fire::Idle;
        }
        self.timer_armed = false;
        if !in_sight {
            self.waiting_for_sight = true;
            return Fire::WaitSight;
        }
        self.waiting_for_sight = false;
        self.done += 1;
        Fire::Reload
    }
}

/// The Trouble page: what there is to say when the page never came.
/// One line, a smaller hint under it, and the only thing worth
/// offering — another go (`officeTrouble` carries the click back).
/// Mac draws this in Stage.swift over `Palette.ground`; on Linux the
/// failed page itself is replaced by this document.
pub fn trouble_html(message: &str, dark: bool) -> String {
    fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
    let mut lines = message.splitn(2, '\n');
    let first = escape(lines.next().unwrap_or(message));
    let second = lines.next().map(escape);
    let pick = |pair: crate::design::Pair| {
        if dark {
            pair.dark.hex()
        } else {
            pair.light.hex()
        }
    };
    let ground = pick(Palette::GROUND);
    let ink = pick(Palette::INK);
    let muted = pick(Palette::MUTED);
    let hint = match second {
        Some(line) if !line.is_empty() => {
            format!("<div style=\"font-size:12px;color:{muted};margin-top:4px\">{line}</div>")
        }
        _ => String::new(),
    };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <style>html,body{{height:100%;margin:0;background:{ground};}}\
         body{{display:flex;align-items:center;justify-content:center;\
         font-family:-apple-system,'Segoe UI',system-ui,sans-serif;text-align:center;}}\
         button{{background:none;border:none;font:inherit;font-size:12px;color:{muted};\
         cursor:pointer;padding:6px 10px;}}\
         button:hover{{color:{ink};}}</style></head>\
         <body><div><div style=\"font-size:14px;color:{ink}\">{first}</div>{hint}\
         <div style=\"margin-top:10px\">\
         <button onclick=\"window.webkit.messageHandlers.officeTrouble.postMessage('retry')\">Try again</button>\
         </div></div></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_are_one_three_eight_seconds() {
        assert_eq!(delay_after(0), Some(1000));
        assert_eq!(delay_after(1), Some(3000));
        assert_eq!(delay_after(2), Some(8000));
        assert_eq!(delay_after(3), None);
    }

    #[test]
    fn a_frame_load_interrupted_is_cancelled_not_failed() {
        // Seen live: a download's navigation reports this.
        assert!(is_cancelled("WebKitNetworkError", 302));
        assert!(is_cancelled("WebKitPolicyError", 102));
        assert!(!is_cancelled("WebKitNetworkError", 300));
        assert!(!is_cancelled("WebKitPolicyError", 101));
    }

    #[test]
    fn a_lookup_failure_is_told_by_its_message() {
        assert!(is_lookup_failure(
            "WebKitNetworkError",
            300,
            "Error resolving \"example.com\": Name or service not known"
        ));
        assert!(is_lookup_failure(
            "WebKitNetworkError",
            399,
            "Temporary failure in name resolution"
        ));
        // As WebKitGTK 6 actually reports it (seen live).
        assert!(is_lookup_failure(
            "g-resolver-error-quark",
            0,
            "Error resolving \"nonexistent-site-xyz.invalid\": Name or service not known"
        ));
        // A refused connection is not a lookup.
        assert!(!is_lookup_failure(
            "WebKitNetworkError",
            300,
            "Could not connect: Connection refused"
        ));
        // Nor is the same words in another domain.
        assert!(!is_lookup_failure(
            "SoupNetworkError",
            300,
            "Name or service not known"
        ));
    }

    #[test]
    fn may_retry_takes_only_plain_gets_of_named_sites() {
        let yes = |url: &str| may_retry(url, None, false, false, false);
        assert!(yes("https://example.com/"));
        assert!(yes("http://sub.example.co.uk/x?y=1"));
        assert!(may_retry("https://example.com/", Some("HEAD"), false, false, false));
        assert!(!may_retry("https://example.com/", Some("POST"), false, false, false));
        assert!(!may_retry("https://example.com/", Some("GET"), true, false, false));
        // A form's method matters not: a form is never resent.
        assert!(!may_retry("https://example.com/", Some("GET"), true, false, true));
        // No dot: a machine on some network, not a site.
        assert!(!yes("http://printer/"));
        assert!(!yes("http://localhost:3000/"));
        // Not the web at all.
        assert!(!yes("file:///tmp/example.com.html"));
        assert!(!yes("ftp://example.com/"));
    }

    #[test]
    fn a_guessed_address_is_retried_only_when_known() {
        let url = "https://gogle.cmo/";
        assert!(!may_retry(url, None, false, true, false));
        assert!(may_retry(url, None, false, true, true));
        assert!(may_retry(url, None, false, false, false));
    }

    #[test]
    fn messages_match_the_mac_wording() {
        assert_eq!(
            message_for("WebKitNetworkError", 300, "Error resolving \"x\": Name or service not known"),
            GAVE_UP
        );
        assert_eq!(
            message_for("WebKitNetworkError", 300, "Connection timed out"),
            "The site took too long to answer."
        );
        assert_eq!(
            message_for("WebKitNetworkError", 300, "Could not connect: Connection refused"),
            "The site refused the connection."
        );
        assert_eq!(
            message_for("WebKitTLSErrors", 0, "Certificate has expired"),
            "The connection isn't secure."
        );
        assert_eq!(
            message_for("WebKitNetworkError", 399, "Network is unreachable"),
            "No connection."
        );
        assert_eq!(
            message_for("WebKitNetworkError", 399, "Something else entirely"),
            "The page didn't load."
        );
    }

    #[test]
    fn tries_run_one_three_eight_then_give_up() {
        let mut retry = Retry::default();
        let url = "https://example.com/";
        let unknown = |_: &str| false;
        // First failure: wait a second.
        assert_eq!(retry.failed(url, &unknown, true), (TRYING, Failed::Wait(1000)));
        assert!(retry.pending());
        // The try fires and fails again: three seconds.
        assert_eq!(retry.fire(true), Fire::Reload);
        assert_eq!(retry.failed(url, &unknown, true), (TRYING, Failed::Wait(3000)));
        assert_eq!(retry.fire(true), Fire::Reload);
        assert_eq!(retry.failed(url, &unknown, true), (TRYING, Failed::Wait(8000)));
        assert_eq!(retry.fire(true), Fire::Reload);
        // Used up.
        assert_eq!(retry.failed(url, &unknown, true), (GAVE_UP, Failed::GaveUp));
        assert!(!retry.pending());
        assert_eq!(retry.fire(true), Fire::Idle);
    }

    #[test]
    fn out_of_sight_waits_for_the_tab_to_be_looked_at() {
        let mut retry = Retry::default();
        let url = "https://example.com/";
        let unknown = |_: &str| false;
        assert_eq!(retry.failed(url, &unknown, false), (TRYING, Failed::Sight));
        // Firing unseen stays waiting.
        assert_eq!(retry.fire(false), Fire::WaitSight);
        assert!(retry.waiting_for_sight());
        // Looked at: goes now.
        assert_eq!(retry.fire(true), Fire::Reload);
        assert_eq!(retry.done(), 1);
    }

    #[test]
    fn going_elsewhere_ends_the_tries() {
        let mut retry = Retry::default();
        let unknown = |_: &str| false;
        retry.failed("https://example.com/", &unknown, true);
        retry.going_to("https://other.example/", None, false);
        assert!(retry.url().is_none());
        assert!(!retry.pending());
        // Going to the same page keeps them.
        retry.failed("https://example.com/", &unknown, true);
        retry.going_to("https://example.com/", None, false);
        assert_eq!(retry.url(), Some("https://example.com/"));
    }

    #[test]
    fn a_form_page_is_never_retried() {
        let mut retry = Retry::default();
        let unknown = |_: &str| false;
        retry.going_to("https://example.com/send", Some("POST"), true);
        let (text, failed) = retry.failed("https://example.com/send", &unknown, true);
        assert_eq!(text, GAVE_UP);
        assert_eq!(failed, Failed::GaveUp);
    }

    #[test]
    fn a_guessed_typo_is_not_retried_but_a_known_site_is() {
        let url = "https://gogle.cmo/";
        let mut retry = Retry::default();
        retry.typed_guess(url);
        let unknown = |_: &str| false;
        assert_eq!(retry.failed(url, &unknown, true).1, Failed::GaveUp);

        let mut retry = Retry::default();
        retry.typed_guess(url);
        let known = |host: &str| host == "gogle.cmo";
        assert_eq!(retry.failed(url, &known, true).1, Failed::Wait(1000));
    }

    #[test]
    fn the_trouble_page_carries_both_lines_and_the_retry() {
        let html = trouble_html(GAVE_UP, false);
        assert!(html.contains("Couldn't find this site."));
        assert!(html.contains("Check the address or your connection."));
        assert!(html.contains("Try again"));
        assert!(html.contains("officeTrouble"));
        // One line, no hint div.
        let one = trouble_html(TRYING, true);
        assert!(one.contains("Trying again"));
        assert_eq!(one.matches("<div style=\"font-size:12px").count(), 0);
    }
}
