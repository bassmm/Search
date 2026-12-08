//! Dark pages for sites that have no dark look of their own. Port
//! of `Sources/Search/Dusk.swift` and `DuskColours.swift`: whether
//! a page is darkened from its first frame, how a site switched by
//! hand is kept, and the page scripts that measure a page's own
//! colours and darken it.
//!
//! The page script is the Mac's own, extracted by
//! `scripts/extract-js.py` with the colour engine in the slot
//! where `Dusk.page` puts it: each of a page's own rules that
//! sets a colour gets a dark twin, written in relative colour
//! syntax the browser does arithmetic with, and pictures are
//! never touched. While the twins are made — or on a WebKit
//! without relative colours — the page is turned over with a CSS
//! filter on its root and the pictures on it are turned back,
//! exactly as on the Mac.
//!
//! Whether a site needs it is measured, never read off what the
//! site says: the page's colours are sampled, and a site already
//! dark is left alone. What each site measured is kept for this
//! run only, never written down, exactly as on the Mac — a kept
//! list would be a list of every site visited, outside History
//! and its Clear.

/// Sample the page's own background and say which side of the
/// middle its luminance falls on: `"light"` or `"dark"`. Body
/// first, then the root element when the body's is transparent.
pub const MEASURE_JS: &str = "(function(){function lum(c){var a=(''+c).match(/[0-9.]+/g);if(!a||a.length<3)return null;if(a.length>3&&+a[3]===0)return null;function f(i){var x=+a[i]/255;return x<=0.03928?x/12.92:Math.pow((x+0.055)/1.055,2.4)}return 0.2126*f(0)+0.7152*f(1)+0.0722*f(2)}function bg(el){return el?getComputedStyle(el).backgroundColor:''}var L=lum(bg(document.body));if(L===null)L=lum(bg(document.documentElement));if(L===null)return 'light';return L<0.5?'dark':'light'})()";

/// Turn the page over: invert the root, and turn the pictures
/// back. Idempotent — one style element, replaced each time.
pub const APPLY_JS: &str = "(function(){var s=document.getElementById('office-dusk');if(!s){s=document.createElement('style');s.id='office-dusk';(document.head||document.documentElement).appendChild(s)}s.textContent='html{filter:invert(1) hue-rotate(180deg)}img,video,canvas,picture,svg,iframe{filter:invert(1) hue-rotate(180deg)}'})()";

/// Let the page go, back to its own colours.
pub const REMOVE_JS: &str = "(function(){var s=document.getElementById('office-dusk');if(s)s.remove()})()";

/// The Mac's page script (`Dusk.script`), with the colour
/// engine (`DuskColours.engine`) where its slot sits: one
/// function of a config, run in every frame before the
/// document.
pub const PAGE_SCRIPT: &str = include_str!("../js/dusk-script.js");

/// The colour engine: a function of the document and the
/// page script's own sheets, making a dark twin for each of
/// the page's rules that sets a colour, and nil where the
/// browser cannot do relative colours.
pub const COLOURS_JS: &str = include_str!("../js/dusk-colours.js");

/// Where the engine goes in the page script.
pub const COLOURS_SLOT: &str = "/*COLOURS*/";

fn whole_script() -> &'static str {
    static WHOLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    WHOLE.get_or_init(|| PAGE_SCRIPT.replace(COLOURS_SLOT, COLOURS_JS))
}

/// The config a page is told: only its own site's answer,
/// never the list of sites switched or measured, as on the
/// Mac. `known_dark` is what the site measured — true, dark
/// by itself; false, light; none, not measured yet.
pub fn config_json(host: &str, choice: Option<bool>, known_dark: Option<bool>) -> String {
    serde_json::json!({
        "on": true,
        "host": host,
        "mode": "colours",
        "choice": choice,
        "known": known_dark,
    })
    .to_string()
}

/// The page script run as a function of its config, the way
/// `Dusk.page` sends it: `(<whole>)(<config>);`.
pub fn page_script(config_json: &str) -> String {
    format!("({})({config_json});", whole_script())
}

/// Taking a page over, or letting it go: the script for the
/// page up now, as `Dusk.update` sends it.
pub fn update_script(config_json: Option<&str>) -> String {
    match config_json {
        Some(config) => {
            format!("window.__officeDusk && window.__officeDusk.update({config})")
        }
        None => LET_GO.to_string(),
    }
}

/// Letting a page go: its own colours restored.
pub const LET_GO: &str = "window.__officeDusk && window.__officeDusk.update({ on: false })";

/// A private tab's Ctrl+Shift+D, off: this page only,
/// whatever it measured, kept nowhere.
pub const FORCE_OFF: &str = "window.__officeDusk && window.__officeDusk.force(false)";

/// A private tab's Ctrl+Shift+D, on: this page forced dark.
pub fn forced_script(host: &str, on: bool, known_dark: Option<bool>) -> String {
    if on {
        page_script(&config_json(host, Some(true), known_dark))
    } else {
        FORCE_OFF.to_string()
    }
}

/// What to do with a freshly loaded (or frame-darkened) page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Put the filter page on it now.
    Darken,
    /// Leave it to its own colours.
    Leave,
    /// Its colours have not been read this run: measure first.
    Measure,
}

/// The Mac's `wanted`/`unsure`, as one decision: on, the frame
/// dark, and a host known, a hand choice wins; a site measured
/// light this run is darkened at once; anything else is measured
/// first. `seen_light` is what the site measured this run —
/// `Some(true)` measured light, `Some(false)` measured dark,
/// `None` not measured yet.
pub fn decide(on: bool, frame_dark: bool, chosen: Option<bool>, seen_light: Option<bool>) -> Action {
    if !on || !frame_dark {
        return Action::Leave;
    }
    match chosen {
        Some(true) => Action::Darken,
        Some(false) => Action::Leave,
        None => match seen_light {
            Some(true) => Action::Darken,
            Some(false) => Action::Leave,
            None => Action::Measure,
        },
    }
}

/// The Mac's `choose`, kept: what to store for a hand choice.
/// `measured_light` is what the measuring would do on its own —
/// darken a light page — so a choice agreeing with it stores
/// nothing, and only a choice against it is kept.
pub fn choose(darkened: bool, measured_light: bool) -> Option<bool> {
    if darkened == measured_light {
        None
    } else {
        Some(darkened)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_or_light_frame_never_darkens() {
        assert_eq!(decide(false, true, Some(true), Some(true)), Action::Leave);
        assert_eq!(decide(true, false, Some(true), Some(true)), Action::Leave);
        assert_eq!(decide(true, false, None, None), Action::Leave);
    }

    #[test]
    fn a_hand_choice_wins_over_the_measuring() {
        assert_eq!(decide(true, true, Some(true), Some(false)), Action::Darken);
        assert_eq!(decide(true, true, Some(false), Some(true)), Action::Leave);
    }

    #[test]
    fn known_light_darkens_and_known_dark_is_left() {
        assert_eq!(decide(true, true, None, Some(true)), Action::Darken);
        assert_eq!(decide(true, true, None, Some(false)), Action::Leave);
    }

    #[test]
    fn unmeasured_sites_are_measured_first() {
        assert_eq!(decide(true, true, None, None), Action::Measure);
    }

    #[test]
    fn a_choice_agreeing_with_the_measuring_is_not_kept() {
        assert_eq!(choose(true, true), None);
        assert_eq!(choose(false, false), None);
        assert_eq!(choose(true, false), Some(true));
        assert_eq!(choose(false, true), Some(false));
    }

    #[test]
    fn scripts_measure_apply_and_let_go() {
        assert!(MEASURE_JS.contains("document.body"));
        assert!(MEASURE_JS.contains("'light'"));
        assert!(APPLY_JS.contains("office-dusk"));
        assert!(APPLY_JS.contains("invert(1) hue-rotate(180deg)"));
        assert!(REMOVE_JS.contains("office-dusk"));
    }

    #[test]
    fn page_script_carries_the_engine_in_its_slot() {
        assert!(PAGE_SCRIPT.contains(COLOURS_SLOT));
        let script = page_script(&config_json("example.com", None, Some(false)));
        assert!(!script.contains(COLOURS_SLOT), "the slot is filled");
        // The engine's own words, and the page script's.
        assert!(script.contains("oklch(from "));
        assert!(script.contains("officeDusk"));
        assert!(script.contains("data-office-dusk"));
        assert!(script.starts_with('('));
        let config: serde_json::Value = serde_json::from_str(
            &config_json("example.com", None, Some(false)),
        )
        .unwrap();
        assert_eq!(config["known"], false);
        assert_eq!(config["choice"], serde_json::Value::Null);
    }

    #[test]
    fn config_carries_only_the_sites_own_answer() {
        let value: serde_json::Value =
            serde_json::from_str(&config_json("example.com", Some(true), None)).unwrap();
        assert_eq!(value["on"], true);
        assert_eq!(value["host"], "example.com");
        assert_eq!(value["mode"], "colours");
        assert_eq!(value["choice"], true);
        assert_eq!(value["known"], serde_json::Value::Null);
        assert_eq!(update_script(None), LET_GO);
        assert!(update_script(Some("{}")).contains("__officeDusk.update({})"));
        assert_eq!(forced_script("example.com", false, None), FORCE_OFF);
        assert!(forced_script("example.com", true, None).contains(r#""choice":true"#));
    }
}
