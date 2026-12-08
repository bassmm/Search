//! What a kept password is, and which of them belong to a page.
//! A port of the matching half of the Mac app's `Vault.swift`: a
//! sign-in rarely lives on the page it was saved from, so accounts
//! are matched by site — the exact host first, then anything
//! sharing its registrable domain. The secrets themselves live in
//! the desktop's Secret Service (see the app), never in a file here.

use crate::registrable;

/// The Mac app's forms script (Forms.swift), extracted by
/// `scripts/extract-js.py`: it finds sign-in boxes, says what was
/// sent, and fills what the browser hands it.
pub const FORMS_JS: &str = include_str!("../js/forms-script.js");

/// A compact stand-in for the public suffix list, for the domain
/// test: the common two-level suffixes under country codes, and
/// well-known places that hand out subdomains. The Mac asks the
/// platform; this covers the sites people sign in to. Any single
/// label (a top-level domain) is a suffix in its own right.
fn is_public_suffix(name: &str) -> bool {
    !name.contains('.')
        || matches!(
            name,
            "ac.uk" | "co.uk" | "gov.uk" | "me.uk" | "net.uk" | "org.uk" | "sch.uk"
                | "ac.nz" | "co.nz" | "geek.nz" | "net.nz" | "org.nz" | "school.nz"
                | "com.au" | "net.au" | "org.au" | "edu.au" | "gov.au" | "asn.au" | "id.au"
                | "com.br" | "net.br" | "org.br" | "gov.br" | "edu.br"
                | "co.jp" | "or.jp" | "ne.jp" | "ac.jp" | "go.jp"
                | "co.kr" | "or.kr" | "ne.kr" | "ac.kr" | "go.kr"
                | "com.cn" | "net.cn" | "org.cn" | "gov.cn" | "edu.cn" | "ac.cn"
                | "com.tw" | "net.tw" | "org.tw" | "gov.tw" | "edu.tw"
                | "co.in" | "com.in" | "net.in" | "org.in" | "gov.in" | "edu.in" | "firm.in"
                | "com.mx" | "net.mx" | "org.mx" | "gob.mx" | "edu.mx"
                | "co.za" | "org.za" | "net.za" | "gov.za" | "ac.za"
                | "com.sg" | "net.sg" | "org.sg" | "gov.sg" | "edu.sg"
                | "com.hk" | "net.hk" | "org.hk" | "gov.hk" | "edu.hk"
                | "co.il" | "org.il" | "net.il" | "gov.il" | "ac.il" | "muni.il"
                | "com.pl" | "net.pl" | "org.pl" | "gov.pl" | "edu.pl"
                | "com.tr" | "net.tr" | "org.tr" | "gov.tr" | "edu.tr" | "k12.tr"
                | "com.ar" | "net.ar" | "org.ar" | "gob.ar" | "edu.ar"
                | "com.co" | "net.co" | "org.co" | "gov.co" | "edu.co"
                | "co.id" | "com.id" | "or.id" | "net.id" | "ac.id" | "go.id"
                | "com.my" | "net.my" | "org.my" | "gov.my" | "edu.my"
                | "com.ph" | "net.ph" | "org.ph" | "gov.ph" | "edu.ph"
                | "com.vn" | "net.vn" | "org.vn" | "gov.vn" | "edu.vn"
                | "com.pk" | "net.pk" | "org.pk" | "gov.pk" | "edu.pk"
                | "com.ng" | "net.ng" | "org.ng" | "gov.ng" | "edu.ng"
                | "com.eg" | "net.eg" | "org.eg" | "gov.eg" | "edu.eg"
                | "co.ke" | "or.ke" | "ne.ke" | "go.ke" | "ac.ke"
                | "com.pe" | "net.pe" | "org.pe" | "gob.pe" | "edu.pe"
                | "com.ve" | "net.ve" | "org.ve" | "gob.ve" | "edu.ve"
                | "com.cl" | "gob.cl" | "edu.cl"
                | "com.ec" | "net.ec" | "org.ec" | "gob.ec" | "edu.ec"
                | "co.ir" | "ac.ir" | "gov.ir" | "org.ir" | "net.ir"
                | "co.th" | "ac.th" | "go.th" | "or.th" | "net.th"
                | "com.bd" | "net.bd" | "org.bd" | "gov.bd" | "ac.bd" | "edu.bd"
                | "com.np" | "org.np" | "gov.np" | "edu.np"
                | "com.lk" | "org.lk" | "gov.lk" | "edu.lk"
                | "com.kw" | "org.kw" | "gov.kw" | "edu.kw"
                | "com.qa" | "org.qa" | "gov.qa" | "edu.qa"
                | "com.sa" | "org.sa" | "gov.sa" | "edu.sa"
                | "com.ae" | "org.ae" | "gov.ae" | "ac.ae"
                | "com.om" | "org.om" | "gov.om" | "ac.om"
                | "com.jo" | "org.jo" | "gov.jo" | "ac.jo"
                | "com.ma" | "org.ma" | "gov.ma" | "ac.ma"
                | "com.dz" | "org.dz" | "gov.dz" | "ac.dz"
                | "com.tn" | "org.tn" | "gov.tn" | "ac.tn"
                | "com.ua" | "net.ua" | "org.ua" | "gov.ua" | "edu.ua"
                | "com.by" | "net.by" | "org.by" | "gov.by" | "edu.by"
                | "com.ru" | "net.ru" | "org.ru" | "gov.ru" | "edu.ru"
                | "com.kz" | "org.kz" | "gov.kz" | "edu.kz"
                | "com.uz" | "org.uz" | "gov.uz" | "edu.uz"
                | "com.ge" | "org.ge" | "gov.ge" | "edu.ge"
                | "com.am" | "org.am" | "gov.am" | "edu.am"
                | "com.az" | "org.az" | "gov.az" | "edu.az"
                | "com.md" | "org.md" | "gov.md" | "edu.md"
                // Places that hand out subdomains.
                | "github.io" | "gitlab.io" | "herokuapp.com" | "herokussl.com"
                | "netlify.app" | "vercel.app" | "pages.dev" | "workers.dev"
                | "firebaseapp.com" | "web.app" | "appspot.com"
                | "azurewebsites.net" | "cloudapp.azure.com" | "azureedge.net"
                | "s3.amazonaws.com" | "amazonaws.com"
                | "blogspot.com" | "wordpress.com" | "tumblr.com" | "medium.com"
                | "substack.com" | "wixsite.com" | "myshopify.com"
                | "glitch.me" | "replit.dev" | "repl.co" | "codepen.io"
                | "jsfiddle.net" | "stackblitz.io" | "surge.sh" | "deno.dev"
                | "fly.dev" | "onrender.com" | "railway.app" | "bitbucket.io"
                | "readthedocs.io" | "gitbook.io" | "notion.site"
                | "framer.website" | "webflow.io" | "supabase.co" | "supabase.in"
        )
}

/// The site a kept password belongs to: `host`'s registrable
/// domain ("accounts.google.com" -> "google.com"), or the host
/// itself when it has none.
pub fn site_of(host: &str) -> String {
    registrable::domain(&host.to_lowercase(), Some(&is_public_suffix))
}

/// The attributes every kept password carries in the Secret
/// Service, so the browser's own items are found apart from other
/// apps'. The server is the exact host the sign-in was sent to.
pub const APPLICATION: &str = "app.search.Linux";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The host the password was kept for, as sent.
    pub server: String,
    pub user: String,
    /// When it was kept, seconds since the epoch. Newest fills first.
    pub created: i64,
}

/// Whether a kept password's server belongs to `host`'s site: the
/// same host, or sharing its registrable domain.
pub fn belongs(server: &str, host: &str) -> bool {
    let server = server.to_lowercase();
    let host = host.to_lowercase();
    server == host || site_of(&server) == site_of(&host)
}

/// The password to fill for `host`: an exact-host account whose
/// name matches the box's, then an exact-host account (newest
/// first), then the site's other accounts the same way. `None`
/// when nothing kept belongs to the site.
pub fn pick<'a>(kept: &'a [Kept], host: &str, user_hint: &str) -> Option<&'a Kept> {
    let host = host.to_lowercase();
    let mut exact: Vec<&Kept> = Vec::new();
    let mut wider: Vec<&Kept> = Vec::new();
    for item in kept {
        if item.server.to_lowercase() == host {
            exact.push(item);
        } else if belongs(&item.server, &host) {
            wider.push(item);
        }
    }
    named(&exact, user_hint)
        .or_else(|| newest(&exact))
        .or_else(|| named(&wider, user_hint))
        .or_else(|| newest(&wider))
}

fn named<'a>(items: &[&'a Kept], user: &str) -> Option<&'a Kept> {
    items
        .iter()
        .find(|item| !user.is_empty() && item.user == user)
        .copied()
}

fn newest<'a>(items: &[&'a Kept]) -> Option<&'a Kept> {
    items.iter().max_by_key(|item| item.created).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(server: &str, user: &str, created: i64) -> Kept {
        Kept { server: server.to_string(), user: user.to_string(), created }
    }

    #[test]
    fn sites_match_the_mac_vault_rule() {
        assert_eq!(site_of("accounts.google.com"), "google.com");
        assert_eq!(site_of("www.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(site_of("evil.github.io"), "evil.github.io");
        assert_eq!(site_of("example.com"), "example.com");
        assert_eq!(site_of("localhost"), "localhost");
        assert!(belongs("example.com", "accounts.example.com"));
        assert!(!belongs("example.com", "example.org"));
        assert!(!belongs("victim.github.io", "evil.github.io"));
    }

    #[test]
    fn pick_prefers_the_exact_host_and_the_named_account() {
        let kept = vec![
            kept("example.com", "old@example.com", 10),
            kept("accounts.example.com", "new@example.com", 20),
            kept("login.example.com", "other@example.com", 30),
        ];
        assert_eq!(pick(&kept, "accounts.example.com", "").unwrap().user, "new@example.com");
        assert_eq!(
            pick(&kept, "accounts.example.com", "old@example.com").unwrap().user,
            "new@example.com",
            "an exact-host account beats a named wider one"
        );
        assert_eq!(pick(&kept, "app.example.com", "other@example.com").unwrap().user, "other@example.com");
        assert_eq!(pick(&kept, "app.example.com", "").unwrap().user, "other@example.com");
        assert_eq!(pick(&kept, "elsewhere.org", ""), None);
    }
}
