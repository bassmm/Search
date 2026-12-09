//! Port of `Sources/Search/EmailTypo.swift`: "Did you mean …?"
//! for the news-by-email field. A likely typo in the domain
//! (gmail.con, gnail.com, studio.cmo) gives the corrected
//! address; anything else, including every real domain not
//! listed here, gives nothing. The address is worked out here:
//! it is never sent anywhere to be checked, and never corrected
//! without a click. The UI that asks is the newsletter opt-in,
//! which arrives with the home page work.

pub const PROVIDERS: [&str; 18] = [
    "gmail.com", "icloud.com", "me.com", "mac.com", "outlook.com", "hotmail.com", "live.com",
    "yahoo.com", "proton.me", "protonmail.com", "pm.me", "fastmail.com", "hey.com", "aol.com",
    "gmx.com", "web.de", "qq.com", "163.com",
];

const ALSO_REAL: [&str; 9] = [
    "mail.com", "email.com", "ymail.com", "foxmail.com", "googlemail.com", "126.com", "msn.com",
    "gmx.de", "gmx.net",
];

const TLDS: [&str; 11] = [
    "com", "co", "net", "org", "io", "me", "app", "dev", "fr", "de", "uk",
];

const SLIPS: [(&str, &str); 11] = [
    ("gmail.con", "gmail.com"),
    ("gmail.cin", "gmail.com"),
    ("gnail.com", "gmail.com"),
    ("gmial.com", "gmail.com"),
    ("gmal.com", "gmail.com"),
    ("gamil.com", "gmail.com"),
    ("icloud.con", "icloud.com"),
    ("iclod.com", "icloud.com"),
    ("outlok.com", "outlook.com"),
    ("hotmial.com", "hotmail.com"),
    ("yaho.com", "yahoo.com"),
];

const TLD_SLIPS: [(&str, &str); 3] = [("col", "com"), ("cmo", "com"), ("vom", "com")];

/// Damerau-Levenshtein distance (optimal string alignment).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len());
    }
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        d[i][0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

/// How far a typed domain may be from a provider: short names
/// are too close to real domains to guess at.
fn reach(provider: &str) -> usize {
    let n = provider.chars().count();
    if n >= 9 {
        2
    } else if n >= 7 {
        1
    } else {
        0
    }
}

fn fix(domain: &str) -> Option<String> {
    if PROVIDERS.contains(&domain) || ALSO_REAL.contains(&domain) {
        return None;
    }
    if let Some((_, slip)) = SLIPS.iter().find(|(from, _)| *from == domain) {
        return Some(slip.to_string());
    }
    let mut best: Option<&str> = None;
    let mut best_distance = usize::MAX;
    for provider in PROVIDERS {
        let n = distance(domain, provider);
        if n > 0 && n <= reach(provider) && n < best_distance {
            best = Some(provider);
            best_distance = n;
        }
    }
    if let Some(best) = best {
        return Some(best.to_string());
    }
    // Not a provider: only the ending. Two-letter endings are
    // left alone; every country has one and they are all a
    // letter apart.
    let dot = domain.rfind('.')?;
    let name = &domain[..dot];
    let tld = &domain[dot + 1..];
    if name.is_empty() || TLDS.contains(&tld) {
        return None;
    }
    if let Some((_, slip)) = TLD_SLIPS.iter().find(|(from, _)| *from == tld) {
        return Some(format!("{name}.{slip}"));
    }
    if tld.chars().count() < 3 {
        return None;
    }
    let near = TLDS
        .iter()
        .find(|candidate| candidate.chars().count() >= 3 && distance(tld, candidate) == 1)?;
    Some(format!("{name}.{near}"))
}

/// The address it was likely meant to be, or nothing.
pub fn suggestion(email: &str) -> Option<String> {
    let email = email.trim();
    let at = email.rfind('@')?;
    if at == 0 {
        return None;
    }
    let local = &email[..at];
    let domain = email[at + 1..].to_lowercase();
    if !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return None;
    }
    let fixed = fix(&domain)?;
    if fixed == domain {
        return None;
    }
    Some(format!("{local}@{fixed}"))
}

/// A press of Join: the line to show instead of sending, or
/// nothing to send as typed. The line shows once for what was
/// typed; the next press with the same address sends it.
pub fn hold(typed: &str, shown_for: Option<&str>) -> Option<String> {
    let typed = typed.trim();
    if Some(typed) == shown_for {
        return None;
    }
    suggestion(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_slips_are_corrected() {
        assert_eq!(suggestion("a@gmail.con"), Some("a@gmail.com".into()));
        assert_eq!(suggestion("a@gnail.com"), Some("a@gmail.com".into()));
        assert_eq!(suggestion("a@icloud.con"), Some("a@icloud.com".into()));
        assert_eq!(suggestion("a@hotmial.com"), Some("a@hotmail.com".into()));
    }

    #[test]
    fn near_providers_are_corrected_within_reach() {
        assert_eq!(suggestion("a@gmial.com"), Some("a@gmail.com".into()));
        assert_eq!(suggestion("a@gmal.com"), Some("a@gmail.com".into()));
        assert_eq!(suggestion("a@yaho.com"), Some("a@yahoo.com".into()));
        assert_eq!(suggestion("a@outlok.com"), Some("a@outlook.com".into()));
    }

    #[test]
    fn a_slipped_ending_is_corrected() {
        assert_eq!(suggestion("a@studio.cmo"), Some("a@studio.com".into()));
        assert_eq!(suggestion("a@studio.col"), Some("a@studio.com".into()));
        assert_eq!(suggestion("a@example.vom"), Some("a@example.com".into()));
        assert_eq!(suggestion("a@example.con"), Some("a@example.com".into()));
    }

    #[test]
    fn real_addresses_are_left_alone() {
        assert_eq!(suggestion("a@gmail.com"), None);
        assert_eq!(suggestion("a@mail.com"), None);
        assert_eq!(suggestion("a@example.org"), None);
        assert_eq!(suggestion("a@sub.example.co.uk"), None);
        assert_eq!(suggestion("a@example.con"), Some("a@example.com".into()));
    }

    #[test]
    fn short_names_are_not_guessed_at() {
        // qq.com is short: reach 0 for the provider itself, but
        // its ending's slip still lands.
        assert_eq!(suggestion("a@qq.con"), Some("a@qq.com".into()));
        assert_eq!(suggestion("a@qr.com"), None);
    }

    #[test]
    fn not_an_address_no_suggestion() {
        assert_eq!(suggestion("no-at-sign"), None);
        assert_eq!(suggestion("@gmail.con"), None);
        assert_eq!(suggestion("a@com"), None);
        assert_eq!(suggestion("a@.gmail.con"), None);
        assert_eq!(suggestion("a@gmail.con."), None);
    }

    #[test]
    fn hold_shows_once_then_sends() {
        assert_eq!(hold("a@gmail.con", None), Some("a@gmail.com".into()));
        assert_eq!(hold("a@gmail.con", Some("a@gmail.con")), None);
        assert_eq!(hold("a@gmail.com", None), None);
    }

    #[test]
    fn distance_is_damerau() {
        assert_eq!(distance("gmial", "gmail"), 1);
        assert_eq!(distance("gmail", "gmail"), 0);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("kitten", "sitting"), 3);
    }
}
