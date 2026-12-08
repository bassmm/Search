//! Dark pages for sites that have no dark look of their own. Port
//! of the decision half of `Sources/Search/Dusk.swift`: whether a
//! page is darkened from its first frame, how a site switched by
//! hand is kept, and the page scripts that measure a page's own
//! colours and turn it over.
//!
//! The Mac generates a dark twin for each of a page's own rules
//! (`DuskColours.swift`) and falls back to a CSS filter on the
//! root, pictures turned back, while the twins are made and on
//! WebKits that cannot do relative colours. Linux ships only the
//! fallback — WebKitGTK here parses relative colours well enough
//! in the reader sheet, but per-page twin generation is its own
//! step — so a darkened page is the filter page, pictures turned
//! back element by element where an element can carry one.
//!
//! Whether a site needs it is measured, never read off what the
//! site says: the page's background luminance is sampled, and a
//! site already dark is left alone. What each site measured is
//! kept for this run only, never written down, exactly as on
//! the Mac — a kept list would be a list of every site visited,
//! outside History and its Clear.

/// Sample the page's own background and say which side of the
/// middle its luminance falls on: `"light"` or `"dark"`. Body
/// first, then the root element when the body's is transparent.
pub const MEASURE_JS: &str = "(function(){function lum(c){var a=(''+c).match(/[0-9.]+/g);if(!a||a.length<3)return null;if(a.length>3&&+a[3]===0)return null;function f(i){var x=+a[i]/255;return x<=0.03928?x/12.92:Math.pow((x+0.055)/1.055,2.4)}return 0.2126*f(0)+0.7152*f(1)+0.0722*f(2)}function bg(el){return el?getComputedStyle(el).backgroundColor:''}var L=lum(bg(document.body));if(L===null)L=lum(bg(document.documentElement));if(L===null)return 'light';return L<0.5?'dark':'light'})()";

/// Turn the page over: invert the root, and turn the pictures
/// back. Idempotent — one style element, replaced each time.
pub const APPLY_JS: &str = "(function(){var s=document.getElementById('office-dusk');if(!s){s=document.createElement('style');s.id='office-dusk';(document.head||document.documentElement).appendChild(s)}s.textContent='html{filter:invert(1) hue-rotate(180deg)}img,video,canvas,picture,svg,iframe{filter:invert(1) hue-rotate(180deg)}'})()";

/// Let the page go, back to its own colours.
pub const REMOVE_JS: &str = "(function(){var s=document.getElementById('office-dusk');if(s)s.remove()})()";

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
}
