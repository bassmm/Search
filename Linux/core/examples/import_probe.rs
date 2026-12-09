//! Reads every installed browser profile the way the app's
//! import does and prints what it finds. A development probe
//! for validating import against real profiles:
//! `cargo run -p search-core --example import_probe`.

use search_core::import::{
    chromium_bookmarks, chromium_history, chromium_key, chromium_logins, chromium_sources,
    linux_basic_key, mozilla_bookmarks, mozilla_history, mozilla_logins, mozilla_sources,
    profiles_of, snapshot, Kind,
};

fn main() {
    let mut sources = chromium_sources();
    sources.extend(mozilla_sources());
    for source in &sources {
        let profiles = profiles_of(source);
        if profiles.is_empty() {
            continue;
        }
        println!("== {} root={}", source.name, source.root.display());
        for profile in &profiles {
            println!(" profile: {}", profile.display());
            match source.kind {
                Kind::Chromium => {
                    if let Ok(text) = std::fs::read_to_string(profile.join("Bookmarks")) {
                        println!("  bookmarks: {}", chromium_bookmarks(&text).len());
                    }
                    if let Some(copy) = snapshot(&profile.join("History")) {
                        println!("  history: {}", chromium_history(&copy, 3000).len());
                    }
                    let key = std::fs::read_to_string(source.root.join("Local State"))
                        .ok()
                        .and_then(|text| chromium_key(&text, "peanuts"))
                        .unwrap_or_else(|| linux_basic_key("peanuts"));
                    for name in ["Login Data", "Login Data For Account"] {
                        if let Some(copy) = snapshot(&profile.join(name)) {
                            for login in chromium_logins(&copy, &key) {
                                println!(
                                    "  login: {} user={:?} password={:?}",
                                    login.host, login.user, login.password
                                );
                            }
                        }
                    }
                }
                Kind::Mozilla => {
                    if let Some(copy) = snapshot(&profile.join("places.sqlite")) {
                        println!("  bookmarks: {}", mozilla_bookmarks(&copy).len());
                        println!("  history: {}", mozilla_history(&copy, 3000).len());
                    }
                    match mozilla_logins(profile) {
                        Ok((logins, never)) => {
                            for login in &logins {
                                println!(
                                    "  login: {} user={:?} password={:?}",
                                    login.host, login.user, login.password
                                );
                            }
                            if !never.is_empty() {
                                println!("  never-ask hosts: {never:?}");
                            }
                        }
                        Err(error) => println!("  logins error: {error:?}"),
                    }
                }
            }
        }
    }
}
