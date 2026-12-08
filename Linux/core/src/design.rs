//! Port of `Sources/Search/Design.swift`: the palette, the row greys,
//! and the metrics. Every colour is a pair, one for a light window
//! and one for a dark, and resolves against the window's appearance.
//! Nothing else in the Linux app may hardcode a colour or a chrome
//! size; it goes through these tokens, exactly as on the Mac.
//!
//! The stylesheet generator turns the tokens into GTK CSS with both
//! appearance blocks, so the window follows the system scheme live,
//! the way the Mac app follows the Mac when Settings say "System".

/// An sRGB colour, channels in 0.0 to 1.0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Rgb {
        Rgb { r, g, b }
    }

    pub const fn grey(value: f32) -> Rgb {
        Rgb {
            r: value,
            g: value,
            b: value,
        }
    }

    pub fn hex(&self) -> String {
        fn byte(v: f32) -> u32 {
            (v.clamp(0.0, 1.0) * 255.0).round() as u32
        }
        format!("#{:02x}{:02x}{:02x}", byte(self.r), byte(self.g), byte(self.b))
    }
}

/// A colour with an alpha channel, for the row greys. The Mac draws
/// them as black at low alpha on light ground and white at low alpha
/// on dark ground, so a row tints whatever it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn css(&self) -> String {
        fn byte(v: f32) -> u32 {
            (v.clamp(0.0, 1.0) * 255.0).round() as u32
        }
        format!(
            "rgba({}, {}, {}, {})",
            byte(self.r),
            byte(self.g),
            byte(self.b),
            self.a
        )
    }
}

/// One colour, two appearances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub light: Rgb,
    pub dark: Rgb,
}

impl Pair {
    pub const fn grey(light: f32, dark: f32) -> Pair {
        Pair {
            light: Rgb::grey(light),
            dark: Rgb::grey(dark),
        }
    }

    pub const fn tint(light: Rgb, dark: Rgb) -> Pair {
        Pair { light, dark }
    }

    pub fn for_dark(&self, dark: bool) -> Rgb {
        if dark {
            self.dark
        } else {
            self.light
        }
    }
}

/// `Greys.shade`: black at `light` alpha on a light window, white at
/// `dark` alpha on a dark one.
const fn shade(light: f32, dark: f32) -> (Rgba, Rgba) {
    (
        Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: light,
        },
        Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: dark,
        },
    )
}

/// The row greys on the plain ground (`Greys.white` in Swift): the
/// column with the page edge to edge, which is the Linux layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Greys {
    pub wash: (Rgba, Rgba),
    pub hover: (Rgba, Rgba),
    pub tile: (Rgba, Rgba),
    pub pin_live: (Rgba, Rgba),
    pub muted: (Rgba, Rgba),
    pub faint: (Rgba, Rgba),
}

impl Greys {
    pub const WHITE: Greys = Greys {
        wash: shade(0.063, 0.073),
        hover: shade(0.035, 0.045),
        tile: shade(0.063 * 0.55, 0.073 * 0.55),
        pin_live: shade(0.10, 0.112),
        muted: shade(0.45, 0.5281),
        faint: shade(0.17, 0.236),
    };

    pub fn css(&self, name: &str, dark: bool) -> String {
        let pick = |pair: &(Rgba, Rgba)| if dark { pair.1 } else { pair.0 };
        format!(
            "@define-color search-{name}-wash {};\n\
             @define-color search-{name}-hover {};\n\
             @define-color search-{name}-tile {};\n\
             @define-color search-{name}-pin-live {};\n\
             @define-color search-{name}-muted {};\n\
             @define-color search-{name}-faint {};",
            pick(&self.wash).css(),
            pick(&self.hover).css(),
            pick(&self.tile).css(),
            pick(&self.pin_live).css(),
            pick(&self.muted).css(),
            pick(&self.faint).css(),
        )
    }
}

/// The palette, token for token from `Palette` in Design.swift.
pub struct Palette;

impl Palette {
    pub const GROUND: Pair = Pair::grey(1.0, 0.11);
    pub const INK: Pair = Pair::grey(0.09, 0.93);
    pub const MUTED: Pair = Pair::grey(0.55, 0.58);
    pub const FAINT: Pair = Pair::grey(0.83, 0.32);
    pub const HAIRLINE: Pair = Pair::grey(0.91, 0.20);
    /// The live tab's ground in the palette pairs. Row backgrounds use
    /// the greys below, which land on the same tones over the ground
    /// they lie on.
    pub const WASH: Pair = Pair::grey(0.937, 0.175);
    pub const HOVER: Pair = Pair::grey(0.965, 0.15);
    /// Around the page's card: the column and the gaps share it.
    pub const FRAME: Pair = Pair::grey(0.955, 0.075);
    pub const RESTING: Pair = Pair::grey(0.80, 0.30);
    pub const SAFE: Pair = Pair::tint(
        Rgb::rgb(0.08, 0.50, 0.24),
        Rgb::rgb(0.29, 0.87, 0.50),
    );
    pub const UNSAFE: Pair = Pair::tint(
        Rgb::rgb(0.71, 0.33, 0.04),
        Rgb::rgb(0.98, 0.75, 0.14),
    );
}

/// Light, dark, or the system's own, mirroring `Look` in Design.swift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Light,
    Dark,
    #[default]
    System,
}

impl Look {
    pub fn parse(text: &str) -> Option<Look> {
        match text.to_ascii_lowercase().as_str() {
            "light" => Some(Look::Light),
            "dark" => Some(Look::Dark),
            "system" => Some(Look::System),
            _ => None,
        }
    }

    /// The concrete scheme a window takes. `system_dark` is whatever
    /// the platform reports (the xdg portal on Linux).
    pub fn resolve(self, system_dark: bool) -> bool {
        match self {
            Look::Light => false,
            Look::Dark => true,
            Look::System => system_dark,
        }
    }
}

/// The metrics that matter to the Linux chrome, token for token from
/// `Metrics` in Design.swift. Points on the Mac read as pixels here.
pub mod metrics {
    pub const CARD_GAP: f32 = 8.0;
    pub const CARD_RADIUS: f32 = 10.0;
    /// The title bar band height.
    pub const STRIP: f32 = 52.0;
    /// One helm door (back, forward, reload).
    pub const DOOR: f32 = 26.0;
    /// A titled tab's parts: lead air, mark, gaps, spring, close slot,
    /// trail air. Everything but the title.
    pub const TAB_LEAD: f32 = 11.0;
    pub const TAB_TRAIL: f32 = 7.0;
    pub const TAB_MARK: f32 = 15.0;
    pub const TAB_SPACING: f32 = 6.0;
    pub const TAB_SPRING: f32 = 2.0;
    pub const TAB_CLOSE_SLOT: f32 = 15.0;
    pub const TAB_FIXED: f32 =
        TAB_LEAD + TAB_MARK + TAB_SPACING + TAB_SPACING + TAB_SPRING + TAB_SPACING + TAB_CLOSE_SLOT + TAB_TRAIL;
    pub const TAB_TITLE_ROOM: f32 = 36.0;
    /// Narrower than this a tab is its mark alone.
    pub const TAB_TITLED: f32 = TAB_FIXED + TAB_TITLE_ROOM;
    pub const TAB_MIN_WIDTH: f32 = 36.0;
    pub const TAB_GAP: f32 = 2.0;
    pub const TAB_WIDTH: f32 = 186.0;
    /// The column of titles down the left.
    pub const SIDE: f32 = 232.0;
    pub const SIDE_MIN: f32 = 176.0;
    pub const SIDE_MAX: f32 = 440.0;
    pub const PIN_WIDTH: f32 = 30.0;
    pub const PLUS_WIDTH: f32 = 30.0;
    pub const FIELD_WIDTH: f32 = 560.0;
    /// Padding inside a settings page, and the settings sidebar width.
    pub const SETTINGS_PAD: f32 = 20.0;
    pub const SETTINGS_SIDEBAR: f32 = 176.0;
    /// Where the traffic lights start; they run from here for 60 points.
    pub const TRAFFIC_LEAD: f32 = 19.0;
}

fn palette_css(dark: bool) -> String {
    format!(
        "@define-color search-ground {};\n\
         @define-color search-ink {};\n\
         @define-color search-muted {};\n\
         @define-color search-faint {};\n\
         @define-color search-hairline {};\n\
         @define-color search-frame {};\n\
         @define-color search-safe {};\n\
         @define-color search-unsafe {};\n\
         {}",
        Palette::GROUND.for_dark(dark).hex(),
        Palette::INK.for_dark(dark).hex(),
        Palette::MUTED.for_dark(dark).hex(),
        Palette::FAINT.for_dark(dark).hex(),
        Palette::HAIRLINE.for_dark(dark).hex(),
        Palette::FRAME.for_dark(dark).hex(),
        Palette::SAFE.for_dark(dark).hex(),
        Palette::UNSAFE.for_dark(dark).hex(),
        Greys::WHITE.css("greys", dark),
    )
}

/// The full GTK stylesheet for one appearance, tokens first, then
/// the widget rules that spend them. GTK does not evaluate color
/// definitions inside media queries, so the app selects light or
/// dark at runtime and reloads this stylesheet when the system
/// scheme changes. Class names carry the `search-` prefix throughout.
pub fn stylesheet(dark: bool) -> String {
    format!("{}\n{}", palette_css(dark), widget_rules())
}

/// The space colours, token for token from `Spaces.colours`:
/// index 0 is none (the grey every space had).
pub const SPACE_COLOURS: [Rgb; 6] = [
    Rgb::rgb(0.45, 0.47, 0.52),
    Rgb::rgb(0.26, 0.52, 0.96),
    Rgb::rgb(0.20, 0.66, 0.45),
    Rgb::rgb(0.96, 0.62, 0.20),
    Rgb::rgb(0.90, 0.33, 0.40),
    Rgb::rgb(0.62, 0.40, 0.90),
];

pub const SPACE_COLOUR_NAMES: [&str; 6] = ["None", "Blue", "Green", "Orange", "Red", "Violet"];

/// A colour in Björn Ottosson's OKLab, as in the Mac's
/// `SpaceGradient.swift`: the wash strengths mix and hold
/// colours there, where steps look even.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OkLab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

impl OkLab {
    pub fn from_rgb(colour: Rgb) -> OkLab {
        fn linear(c: f32) -> f32 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        let (lr, lg, lb) = (linear(colour.r), linear(colour.g), linear(colour.b));
        let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
        let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
        let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();
        OkLab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    fn linear(&self) -> (f32, f32, f32) {
        let l = (self.l + 0.3963377774 * self.a + 0.2158037573 * self.b).powi(3);
        let m = (self.l - 0.1055613458 * self.a - 0.0638541728 * self.b).powi(3);
        let s = (self.l - 0.0894841775 * self.a - 1.2914855480 * self.b).powi(3);
        (
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        )
    }

    fn in_gamut(&self) -> bool {
        let (r, g, b) = self.linear();
        let e = 1e-6;
        r >= -e && r <= 1.0 + e && g >= -e && g <= 1.0 + e && b >= -e && b <= 1.0 + e
    }

    /// Gamma-encoded sRGB. A colour sRGB can't show keeps its
    /// lightness and hue and loses only as much chroma as it
    /// must, as on the Mac.
    pub fn to_rgb(&self) -> Rgb {
        let mut colour = *self;
        if !colour.in_gamut() {
            let (mut low, mut high) = (0.0f32, 1.0f32);
            for _ in 0..16 {
                let mid = (low + high) / 2.0;
                let scaled = OkLab { l: colour.l, a: colour.a * mid, b: colour.b * mid };
                if scaled.in_gamut() {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            colour = OkLab { l: colour.l, a: colour.a * low, b: colour.b * low };
        }
        fn encode(c: f32) -> f32 {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }
        let (r, g, b) = colour.linear();
        Rgb::rgb(encode(r), encode(g), encode(b))
    }

    pub fn chroma(&self) -> f32 {
        (self.a * self.a + self.b * self.b).sqrt()
    }

    /// Held to the wash's band: lightness 0.56...0.80, chroma at
    /// most 0.20, as the Mac's `held` does.
    pub fn held(&self) -> OkLab {
        let chroma = self.chroma();
        let scale = if chroma > 0.20 { 0.20 / chroma } else { 1.0 };
        OkLab {
            l: self.l.clamp(0.56, 0.80),
            a: self.a * scale,
            b: self.b * scale,
        }
    }
}

/// How strongly a space's colour washes the chrome, named as
/// the Mac names it. Anything unrecognised is Subtle, as a
/// strength from a newer Search reads there.
pub const SPACE_STRENGTHS: [&str; 3] = ["subtle", "rich", "vivid"];

fn wash_opacity(strength: &str, dark: bool) -> f32 {
    match strength {
        "rich" => if dark { 0.22 } else { 0.18 },
        "vivid" => if dark { 0.40 } else { 0.30 },
        _ => if dark { 0.11 } else { 0.07 },
    }
}

/// The colour as a wash strength wears it: Rich deepens it in a
/// dark window, Vivid holds its lightness to a band, and both
/// press its chroma up — no more than the band allows, as the
/// Mac's `tone` does. Subtle is the colour as held.
fn wash_tone(lab: OkLab, strength: &str, dark: bool) -> OkLab {
    let (boost, lo, hi) = match strength {
        "rich" => (1.15, 0.0, if dark { 0.72 } else { 1.0 }),
        "vivid" => (1.3, if dark { 0.48 } else { 0.62 }, if dark { 0.58 } else { 1.0 }),
        _ => return lab,
    };
    let chroma = lab.chroma();
    let wanted = (chroma * boost).min(chroma.max(0.20));
    let scale = if chroma > 1e-9 { wanted / chroma } else { 1.0 };
    OkLab {
        l: lab.l.clamp(lo, hi),
        a: lab.a * scale,
        b: lab.b * scale,
    }
}

/// The frame ground washed with a space's colour at a strength,
/// as the Mac's `Spaces.wash` draws it. None, or an index out
/// of range from a newer Search, washes nothing, so such a
/// space looks exactly as unwashed ones do.
pub fn space_wash_hex_strength(colour: i32, strength: &str, dark: bool) -> Option<String> {
    if colour < 1 || colour as usize >= SPACE_COLOURS.len() {
        return None;
    }
    let alpha = wash_opacity(strength, dark);
    let frame = Palette::FRAME.for_dark(dark);
    let lab = OkLab::from_rgb(SPACE_COLOURS[colour as usize]).held();
    let tone = wash_tone(lab, strength, dark).to_rgb();
    let blend = |ground: f32, wash: f32| ground * (1.0 - alpha) + wash * alpha;
    Some(
        Rgb::rgb(
            blend(frame.r, tone.r),
            blend(frame.g, tone.g),
            blend(frame.b, tone.b),
        )
        .hex(),
    )
}

pub fn space_wash_hex(colour: i32, dark: bool) -> Option<String> {
    space_wash_hex_strength(colour, "subtle", dark)
}

/// The stylesheet with a space's wash over the frame colour:
/// the later definition is the one GTK keeps.
pub fn stylesheet_with_wash_strength(dark: bool, colour: i32, strength: &str) -> String {
    let base = stylesheet(dark);
    match space_wash_hex_strength(colour, strength, dark) {
        Some(hex) => format!("{base}\n@define-color search-frame {hex};\n"),
        None => base,
    }
}

pub fn stylesheet_with_wash(dark: bool, colour: i32) -> String {
    stylesheet_with_wash_strength(dark, colour, "subtle")
}

fn widget_rules() -> &'static str {
    "window.search-app { background-color: @search-frame; color: @search-ink; }\n\
     box.search-settings-page { background-color: @search-ground; }\n\
     button.search-traffic { min-width: 12px; min-height: 12px; padding: 0; border-radius: 6px; \
       border: 1px solid rgba(0,0,0,0.14); box-shadow: none; font-size: 9px; color: transparent; }\n\
     button.search-traffic:hover { color: rgba(0,0,0,0.55); }\n\
     button.search-light-close { background-color: #ff5f57; }\n\
     button.search-light-min { background-color: #febc2e; }\n\
     button.search-light-max { background-color: #28c840; }\n\
     box.search-page-card { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 10px; box-shadow: 0 1px 6px rgba(0,0,0,0.10); }\n\
     box.search-address-pill { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 10px; box-shadow: 0 4px 16px rgba(0,0,0,0.16); padding: 4px 6px 4px 12px; }\n\
     entry.search-entry-plain { background: transparent; border: none; box-shadow: none; \
       outline: none; color: @search-ink; min-height: 28px; font-size: 13px; }\n\
     entry.search-entry-plain:focus-within { background: transparent; border: none; outline: none; }\n\
     label.search-tab-mark { background-color: @search-greys-tile; color: @search-greys-muted; \
       border-radius: 4px; font-size: 10px; font-weight: 600; min-width: 15px; min-height: 15px; }\n\
     label.search-newtab-label { color: @search-greys-muted; font-size: 13px; }\n\
     box.search-findbar-card { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 10px; box-shadow: 0 4px 16px rgba(0,0,0,0.16); padding: 6px; }\n\
     headerbar.search-helm { background-color: @search-frame; color: @search-ink; \
       border-bottom: 1px solid @search-hairline; box-shadow: none; min-height: 40px; padding: 6px 10px; }\n\
     headerbar.search-helm > box { border-spacing: 6px; }\n\
     button.search-door { background: transparent; border: none; box-shadow: none; \
       color: @search-ink; min-width: 26px; min-height: 26px; padding: 0; border-radius: 6px; }\n\
     button.search-door:hover { background-color: @search-greys-hover; }\n\
     button.search-door:active { background-color: @search-greys-wash; }\n\
     button.search-door image { color: @search-ink; }\n\
    button.search-space { background: transparent; border: none; box-shadow: none; \
      color: @search-greys-muted; min-width: 26px; min-height: 26px; padding: 0; \
      border-radius: 8px; font-size: 11px; font-weight: 600; }\n\
    button.search-space:hover { background-color: @search-greys-hover; color: @search-ink; }\n\
    button.search-space-current { background-color: @search-greys-wash; color: @search-ink; }\n\
     entry.search-entry { background-color: @search-greys-wash; color: @search-ink; \
       border: 1px solid @search-hairline; border-radius: 8px; box-shadow: none; \
       min-height: 28px; padding: 0 10px; font-size: 13px; }\n\
     entry.search-entry:focus-within { border-color: @search-faint; background-color: @search-ground; }\n\
     entry.search-entry selection { background-color: @search-greys-wash; color: @search-ink; }\n\
     box.search-sidebar { background-color: @search-frame; border-right: 1px solid @search-hairline; }\n\
     scrolledwindow.search-sidebar-scroll { background-color: transparent; }\n\
     list.search-tabs { background-color: transparent; }\n\
     list.search-tabs > row { color: @search-ink; border-radius: 8px; min-height: 30px; \
       padding: 6px 7px 6px 11px; border: none; box-shadow: none; }\n\
     list.search-tabs > row:hover { background-color: @search-greys-hover; }\n\
     list.search-tabs > row:selected { background-color: @search-greys-wash; }\n\
     list.search-tabs > row label.search-tab-title { color: @search-greys-muted; font-size: 13px; }\n\
     list.search-tabs > row:selected label.search-tab-title { color: @search-ink; }\n\
     list.search-tabs > row button.search-tab-close { background: transparent; border: none; \
       box-shadow: none; color: @search-greys-muted; min-width: 15px; min-height: 15px; padding: 0; \
       -gtk-icon-size: 12px; }\n\
     list.search-tabs > row button.search-tab-close:hover { color: @search-ink; }\n\
     list.search-tabs > row:not(:hover) button.search-tab-close { opacity: 0.35; }\n\
     scrolledwindow.search-sidebar-scroll viewport { background-color: transparent; }\n\
     box.search-findbar { background-color: @search-ground; border-top: 1px solid @search-hairline; \
       padding: 4px 6px; }\n\
     entry.search-find-entry { background-color: @search-greys-wash; color: @search-ink; \
       border: 1px solid @search-hairline; border-radius: 8px; box-shadow: none; min-height: 26px; padding: 0 8px; }\n\
     popover { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 10px; box-shadow: 0 6px 24px rgba(0,0,0,0.18); color: @search-ink; }\n\
     popover row:hover { background-color: @search-greys-hover; }\n\
     popover row:selected { background-color: @search-greys-wash; color: @search-ink; }\n\
     tooltip.search-tooltip { background-color: @search-ink; color: @search-ground; border-radius: 6px; }\n\
     scrollbar.search-tabs-scroll slider { background-color: @search-greys-faint; border-radius: 4px; }\n\
     label.search-settings-title { color: @search-ink; font-size: 15px; font-weight: 600; }\n\
     label.search-settings-caption { color: @search-greys-muted; font-size: 12px; }\n\
     box.search-settings-card { background-color: @search-greys-tile; border-radius: 10px; padding: 12px; }\n\
     button.search-segment { background-color: transparent; border: 1px solid @search-hairline; \
       box-shadow: none; color: @search-ink; padding: 4px 12px; }\n\
     button.search-segment:hover { background-color: @search-greys-hover; }\n\
     button.search-segment:checked { background-color: @search-greys-wash; }\n\
     box.search-bookmarksbar { min-height: 30px; background-color: transparent; }\n\
     button.search-bar-item { background: transparent; border: none; box-shadow: none; \
       color: @search-ink; font-size: 12px; padding: 3px 8px; border-radius: 6px; }\n\
     button.search-bar-item:hover { background-color: @search-greys-hover; }\n\
     button.search-panel-row { background: transparent; border: none; box-shadow: none; \
       padding: 6px 8px; border-radius: 8px; }\n\
     button.search-panel-row:hover { background-color: @search-greys-hover; }\n\
     label.search-panel-caption { color: @search-greys-muted; font-size: 11px; }\
     label.search-card-header { color: @search-greys-muted; font-size: 11px; font-weight: 600; }\
     label.search-card-detail { color: @search-greys-muted; font-size: 11px; }\
     label.search-card-rowlabel { color: @search-ink; font-size: 13px; }\
     button.search-card-step { background: transparent; border: none; box-shadow: none; \
       color: @search-ink; min-width: 22px; min-height: 20px; padding: 0; border-radius: 5px; }\
     button.search-card-step:hover { background-color: @search-greys-hover; }\
     togglebutton.search-card-choice { background: transparent; border: 1px solid @search-hairline; \
       box-shadow: none; color: @search-ink; font-size: 12px; padding: 1px 8px; border-radius: 6px; }\
     togglebutton.search-card-choice:checked { background-color: @search-greys-wash; }"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_pairs_match_swift() {
        assert_eq!(Palette::GROUND, Pair::grey(1.0, 0.11));
        assert_eq!(Palette::INK, Pair::grey(0.09, 0.93));
        assert_eq!(Palette::MUTED, Pair::grey(0.55, 0.58));
        assert_eq!(Palette::FAINT, Pair::grey(0.83, 0.32));
        assert_eq!(Palette::HAIRLINE, Pair::grey(0.91, 0.20));
        assert_eq!(Palette::WASH, Pair::grey(0.937, 0.175));
        assert_eq!(Palette::HOVER, Pair::grey(0.965, 0.15));
        assert_eq!(Palette::FRAME, Pair::grey(0.955, 0.075));
        assert_eq!(Palette::SAFE.dark, Rgb::rgb(0.29, 0.87, 0.50));
        assert_eq!(Palette::UNSAFE.light, Rgb::rgb(0.71, 0.33, 0.04));
    }

    #[test]
    fn hex_conversion_rounds_like_a_colour() {
        assert_eq!(Palette::GROUND.light.hex(), "#ffffff");
        assert_eq!(Palette::GROUND.dark.hex(), "#1c1c1c");
        assert_eq!(Palette::INK.light.hex(), "#171717");
        assert_eq!(Palette::SAFE.light.hex(), "#14803d");
    }

    #[test]
    fn greys_match_swift_white_ground() {
        assert_eq!(Greys::WHITE.wash, shade(0.063, 0.073));
        assert_eq!(Greys::WHITE.hover, shade(0.035, 0.045));
        assert_eq!(Greys::WHITE.pin_live, shade(0.10, 0.112));
        assert_eq!(Greys::WHITE.muted, shade(0.45, 0.5281));
        assert_eq!(Greys::WHITE.faint, shade(0.17, 0.236));
    }

    #[test]
    fn metrics_match_swift() {
        assert_eq!(metrics::TAB_FIXED, 68.0);
        assert_eq!(metrics::TAB_TITLED, 104.0);
        assert_eq!(metrics::TAB_WIDTH, 186.0);
        assert_eq!(metrics::SIDE, 232.0);
        assert_eq!(metrics::PIN_WIDTH, 30.0);
        assert_eq!(metrics::CARD_RADIUS, 10.0);
        assert_eq!(metrics::CARD_GAP, 8.0);
        assert_eq!(metrics::TRAFFIC_LEAD, 19.0);
    }

    #[test]
    fn look_resolves_like_swift() {
        assert!(!Look::Light.resolve(true));
        assert!(Look::Dark.resolve(false));
        assert!(Look::System.resolve(true));
        assert!(!Look::System.resolve(false));
        assert_eq!(Look::parse("dark"), Some(Look::Dark));
        assert_eq!(Look::parse("sepia"), None);
    }

    #[test]
    #[test]
    fn space_wash_blends_the_mac_opacities() {
        // None and out-of-range wash nothing, as on the Mac.
        assert_eq!(space_wash_hex(0, false), None);
        assert_eq!(space_wash_hex(0, true), None);
        assert_eq!(space_wash_hex(9, false), None);
        assert_eq!(space_wash_hex(-1, true), None);
        // Blue over the light frame (0.955 grey) at 0.07, and
        // over the dark frame (0.075) at 0.11.
        assert_eq!(space_wash_hex(1, false).as_deref(), Some("#e7ecf4"));
        assert_eq!(space_wash_hex(1, true).as_deref(), Some("#18202c"));
        let washed = stylesheet_with_wash(false, 1);
        assert!(washed.contains("@define-color search-frame #e7ecf4;"));
        assert_eq!(stylesheet_with_wash(false, 0), stylesheet(false));
    }

    #[test]
    fn rich_and_vivid_washes_match_the_mac_toning() {
        // Values computed independently from SpaceGradient.swift:
        // OKLab held, toned (chroma boost, lightness band), blended
        // at the strength's opacity over the frame.
        assert_eq!(space_wash_hex_strength(1, "rich", false).as_deref(), Some("#d2dff6"));
        assert_eq!(space_wash_hex_strength(1, "rich", true).as_deref(), Some("#1b2c47"));
        assert_eq!(space_wash_hex_strength(1, "vivid", false).as_deref(), Some("#bcd2f7"));
        assert_eq!(space_wash_hex_strength(1, "vivid", true).as_deref(), Some("#1c396b"));
        // An unknown strength reads as Subtle, as on the Mac.
        assert_eq!(space_wash_hex_strength(1, "neon", false), space_wash_hex(1, false));
        // OKLab round-trips the palette colours.
        for colour in SPACE_COLOURS {
            let back = OkLab::from_rgb(colour).to_rgb();
            assert!((back.r - colour.r).abs() < 0.002);
            assert!((back.g - colour.g).abs() < 0.002);
            assert!((back.b - colour.b).abs() < 0.002);
        }
    }

    #[test]
    fn stylesheet_carries_one_appearance_and_the_rules() {
        let light = stylesheet(false);
        assert!(light.contains("@define-color search-ground #ffffff;"));
        assert!(!light.contains("@define-color search-ground #1c1c1c;"));
        let dark = stylesheet(true);
        assert!(dark.contains("@define-color search-ground #1c1c1c;"));
        assert!(!dark.contains("@define-color search-ground #ffffff;"));
        for css in [&light, &dark] {
            assert!(css.contains("list.search-tabs > row:selected"));
            assert!(css.contains("button.search-door"));
        assert!(css.contains("button.search-space"));
            assert!(css.contains("entry.search-entry"));
        }
    }
}
