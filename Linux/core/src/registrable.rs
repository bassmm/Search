//! Port of `Sources/Search/Registrable.swift`.
//!
//! The Swift code takes the platform public-suffix test as a parameter
//! (macOS answers through CFNetwork). On Linux the caller supplies the
//! same predicate; a later module will back it with the public suffix
//! list. `None` keeps the Swift behaviour: only the exact host matches.

/// The registrable domain of `host` ("account.apple.com" -> "apple.com"),
/// or the host itself when no domain can be worked out.
pub fn domain<F: Fn(&str) -> bool>(host: &str, is_suffix: Option<&F>) -> String {
    let name = host.to_lowercase().trim_matches('.').to_string();
    let labels: Vec<&str> = name.split('.').collect();
    let is_address = name.contains(':')
        || labels
            .iter()
            .all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_digit()));
    let Some(is_suffix) = is_suffix else {
        return name;
    };
    if is_address || labels.len() <= 1 || is_suffix(&name) {
        return name;
    }
    // Longest suffix that is a public suffix, plus one label.
    for count in (1..labels.len()).rev() {
        let suffix = labels[labels.len() - count..].join(".");
        if is_suffix(&suffix) {
            return labels[labels.len() - count - 1..].join(".");
        }
    }
    name
}

/// Whether two hosts are one site: the same host, or the same registrable
/// domain. Never for an address, nor when no domain could be worked out.
pub fn same_site<F: Fn(&str) -> bool>(one: &str, other: &str, is_suffix: Option<&F>) -> bool {
    let a = one.to_lowercase();
    let b = other.to_lowercase();
    if a == b {
        return true;
    }
    let left = domain(&a, is_suffix);
    left.contains('.') && left == domain(&b, is_suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A stand-in public suffix list, as the Swift regression probe uses
    // the platform test. Enough labels to exercise every case below.
    fn is_suffix(name: &str) -> bool {
        ["com", "io", "uk", "co.uk", "github.io"].contains(&name)
    }

    // Cases translated from Tests/RegistrableRegression/main.swift.
    #[test]
    fn sign_in_frames_are_the_pages_own_site() {
        assert!(same_site("account.apple.com", "idmsa.apple.com", Some(&is_suffix)));
        assert!(same_site("appleid.apple.com", "idmsa.apple.com", Some(&is_suffix)));
    }

    #[test]
    fn same_host_is_same_site() {
        assert!(same_site("example.com", "example.com", Some(&is_suffix)));
    }

    #[test]
    fn another_site_is_not() {
        assert!(!same_site("raindrop.io", "idmsa.apple.com", Some(&is_suffix)));
        assert!(!same_site("apple.com.evil.com", "idmsa.apple.com", Some(&is_suffix)));
    }

    #[test]
    fn sites_under_a_public_suffix_are_not_one() {
        assert!(!same_site("evil.github.io", "victim.github.io", Some(&is_suffix)));
        assert!(!same_site("a.co.uk", "b.co.uk", Some(&is_suffix)));
    }

    #[test]
    fn addresses_are_never_one_site() {
        assert!(!same_site("10.0.0.1", "10.0.0.2", Some(&is_suffix)));
    }

    #[test]
    fn without_suffix_test_only_the_same_host() {
        assert!(!same_site::<fn(&str) -> bool>("a.example.com", "b.example.com", None));
    }
}
