//! Port of `Sources/Search/Design.swift`: the palette, the row greys,
//! and the metrics. Every colour is a pair, one for a light window
//! and one for a dark, and resolves against the window's appearance.
//! Nothing else in the Linux app may hardcode a colour or a chrome
//! size; it goes through these tokens, exactly as on the Mac.
//!
//! The stylesheet generator turns the tokens into GTK CSS with both
//! appearance blocks, so the window follows the system scheme live,
//! the way the Mac app follows the Mac when Settings say "System".

use serde::{Deserialize, Serialize};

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

    /// "#RRGGBB" or "RRGGBB"; None for anything else, as on
    /// the Mac.
    pub fn from_hex(text: &str) -> Option<OkLab> {
        let text = text.trim();
        let text = text.strip_prefix('#').unwrap_or(text);
        if text.len() != 6 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(text, 16).ok()?;
        Some(OkLab::from_rgb(Rgb::rgb(
            ((value >> 16) & 0xFF) as f32 / 255.0,
            ((value >> 8) & 0xFF) as f32 / 255.0,
            (value & 0xFF) as f32 / 255.0,
        )))
    }

    /// From lightness, chroma and hue in degrees, as the
    /// Mac's swatches are picked.
    pub fn from_lch(lightness: f32, chroma: f32, hue_degrees: f32) -> OkLab {
        let h = hue_degrees.to_radians();
        OkLab {
            l: lightness,
            a: chroma * h.cos(),
            b: chroma * h.sin(),
        }
    }

    pub fn hex(&self) -> String {
        self.to_rgb().hex()
    }

    /// Between `self` and `other` at t: straight across OKLab
    /// for the hue, with the chroma going evenly from one
    /// end's to the other's, so the middle is no greyer than
    /// the ends, as on the Mac.
    pub fn mix(&self, other: OkLab, t: f32) -> OkLab {
        let mut out = OkLab {
            l: self.l + (other.l - self.l) * t,
            a: self.a + (other.a - self.a) * t,
            b: self.b + (other.b - self.b) * t,
        };
        let wanted = self.chroma() + (other.chroma() - self.chroma()) * t;
        let has = out.chroma();
        if has > 1e-4 {
            out.a *= wanted / has;
            out.b *= wanted / has;
        }
        out
    }

    /// Along a run of colours, evenly spaced, at t in 0...1.
    pub fn along(colours: &[OkLab], t: f32) -> OkLab {
        if colours.len() <= 1 {
            return colours.first().copied().unwrap_or(OkLab { l: 0.7, a: 0.0, b: 0.0 });
        }
        let spot = t.clamp(0.0, 1.0) * (colours.len() - 1) as f32;
        let at = (spot as usize).min(colours.len() - 2);
        colours[at].mix(colours[at + 1], spot - at as f32)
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

/// A toned colour over the frame ground at a strength: the
/// flat wash's blend, used for every stop of a gradient too.
fn blend_with_frame(wash: Rgb, strength: &str, dark: bool) -> String {
    let alpha = wash_opacity(strength, dark);
    let frame = Palette::FRAME.for_dark(dark);
    let blend = |ground: f32, tone: f32| ground * (1.0 - alpha) + tone * alpha;
    Rgb::rgb(
        blend(frame.r, wash.r),
        blend(frame.g, wash.g),
        blend(frame.b, wash.b),
    )
    .hex()
}

/// A space's gradient: two or three colours instead of one,
/// the way Arc and Ardia theme a space. Port of the Mac's
/// `SpaceGradient`. Only for whoever wants one: a space
/// without one is washed with its colour, or nothing,
/// exactly as before. Removing it gives the space back its
/// colour. The grain flag is kept beside the colours; Linux
/// does not draw grain yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpaceGradient {
    /// The colours in the order they run, "#RRGGBB" in sRGB.
    pub colours: Vec<String>,
    /// The way it runs, in degrees as CSS has them: 0 up,
    /// 90 right, 180 down.
    pub angle: f64,
    /// A faint, still grain over it.
    pub grain: bool,
}

impl SpaceGradient {
    pub const DEFAULT_ANGLE: f64 = 135.0;
    /// The most colours drawn, as on the Mac.
    pub const MOST: usize = 3;
    /// Stops the CSS gradient is sampled at, as on the Mac.
    pub const STOPS: usize = 24;

    pub fn new(colours: Vec<String>) -> SpaceGradient {
        SpaceGradient {
            colours,
            angle: Self::DEFAULT_ANGLE,
            grain: false,
        }
    }

    /// The colours as drawn: the first three that read, each
    /// held to the wash's band.
    pub fn drawn(&self) -> Vec<OkLab> {
        self.colours
            .iter()
            .filter_map(|hex| OkLab::from_hex(hex))
            .take(Self::MOST)
            .map(|lab| lab.held())
            .collect()
    }

    /// Two colours or more that read; otherwise the space's
    /// colour stands.
    pub fn usable(&self) -> bool {
        self.drawn().len() >= 2
    }

    /// Its colours toned at a strength and mixed in OKLab at
    /// `STOPS` stops, evenly spaced: what the gradient is
    /// drawn with.
    pub fn stops(&self, strength: &str, dark: bool) -> Vec<OkLab> {
        let drawn = self.drawn();
        if drawn.len() < 2 {
            return Vec::new();
        }
        let toned: Vec<OkLab> = drawn.iter().map(|lab| wash_tone(*lab, strength, dark)).collect();
        (0..Self::STOPS)
            .map(|step| OkLab::along(&toned, step as f32 / (Self::STOPS - 1) as f32))
            .collect()
    }
}

/// Never fails: a gradient that doesn't read is no gradient,
/// and the space keeps its colour. Failing here would fail
/// the whole list of spaces, as on the Mac.
impl<'de> Deserialize<'de> for SpaceGradient {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        let none = SpaceGradient {
            colours: Vec::new(),
            angle: SpaceGradient::DEFAULT_ANGLE,
            grain: false,
        };
        let Some(fields) = value.as_object() else {
            return Ok(none);
        };
        let colours = fields
            .get("colours")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let angle = fields
            .get("angle")
            .and_then(|value| value.as_f64())
            .filter(|angle| angle.is_finite())
            .unwrap_or(SpaceGradient::DEFAULT_ANGLE);
        let grain = fields.get("grain").and_then(|value| value.as_bool()).unwrap_or(false);
        Ok(SpaceGradient { colours, angle, grain })
    }
}

fn format_angle(angle: f64) -> String {
    if angle.fract() == 0.0 && angle.abs() < 1e15 {
        format!("{}", angle as i64)
    } else {
        let text = format!("{angle:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// The CSS `linear-gradient(...)` a space's gradient is drawn
/// with: its stops toned, blended over the frame ground at
/// the strength, running at its angle across the window.
/// None when the gradient does not read.
pub fn gradient_css(gradient: &SpaceGradient, strength: &str, dark: bool) -> Option<String> {
    let stops = gradient.stops(strength, dark);
    if stops.is_empty() {
        return None;
    }
    let angle = if gradient.angle.is_finite() {
        gradient.angle
    } else {
        SpaceGradient::DEFAULT_ANGLE
    };
    let parts: Vec<String> = stops
        .iter()
        .enumerate()
        .map(|(step, lab)| {
            let pct = step as f64 / (stops.len() - 1) as f64 * 100.0;
            format!("{} {pct:.2}%", blend_with_frame(lab.to_rgb(), strength, dark))
        })
        .collect();
    Some(format!(
        "linear-gradient({}deg, {})",
        format_angle(angle),
        parts.join(", ")
    ))
}

/// The stylesheet for what a space wears: its gradient when
/// it has a usable one — running across the whole window,
/// the column and the helm transparent over it, so the
/// colours carry on where they meet, as on the Mac — else
/// its colour's wash, or nothing.
pub fn stylesheet_with_look(
    dark: bool,
    colour: i32,
    strength: &str,
    gradient: Option<&SpaceGradient>,
) -> String {
    let base = stylesheet(dark);
    if let Some(gradient) = gradient {
        if let Some(css) = gradient_css(gradient, strength, dark) {
            return format!(
                "{base}\nwindow.search-app {{ background-image: {css}; }}\n\
                 box.search-helm, box.search-sidebar {{ background-color: transparent; }}\n"
            );
        }
    }
    stylesheet_with_wash_strength(dark, colour, strength)
}

/// The colours the gradient editor offers: twelve hues at
/// one lightness and chroma, so each washes as strongly as
/// the next, and two quiet ones, as on the Mac.
pub fn gradient_swatches() -> Vec<(&'static str, String)> {
    let hues: [(&str, f32); 12] = [
        ("Red", 25.0),
        ("Orange", 55.0),
        ("Amber", 85.0),
        ("Lime", 125.0),
        ("Green", 150.0),
        ("Teal", 185.0),
        ("Cyan", 215.0),
        ("Blue", 250.0),
        ("Indigo", 275.0),
        ("Violet", 300.0),
        ("Magenta", 330.0),
        ("Pink", 355.0),
    ];
    let mut swatches: Vec<(&'static str, String)> = hues
        .iter()
        .map(|(name, hue)| (*name, OkLab::from_lch(0.70, 0.14, *hue).hex()))
        .collect();
    swatches.push(("Graphite", OkLab::from_lch(0.62, 0.015, 260.0).hex()));
    swatches.push(("Sand", OkLab::from_lch(0.78, 0.045, 75.0).hex()));
    swatches
}

fn gradient_swatch(name: &str) -> String {
    gradient_swatches()
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, hex)| hex.clone())
        .unwrap_or_else(|| "#808080".to_string())
}

/// The ready-made gradients, as on the Mac.
pub fn gradient_presets() -> Vec<(&'static str, SpaceGradient)> {
    let named = |colours: &[&str]| {
        SpaceGradient::new(colours.iter().map(|name| gradient_swatch(name)).collect())
    };
    vec![
        ("Sunrise", named(&["Amber", "Pink"])),
        ("Lagoon", named(&["Teal", "Blue"])),
        ("Orchard", named(&["Lime", "Teal"])),
        ("Dusk", named(&["Indigo", "Magenta", "Orange"])),
        ("Glacier", named(&["Cyan", "Indigo"])),
        ("Ember", named(&["Red", "Amber"])),
    ]
}

/// The grain tile's side, in pixels, as on the Mac.
pub const GRAIN_SIDE: usize = 128;

/// The grain tile's pixels (RGBA, premultiplied): one small
/// tile of noise, the same every launch from the Mac's own
/// little generator, half lighter and half darker than what
/// is under it, laid over a gradient at its strength's
/// faintness (see `Grain` in `SpaceGradient.swift`).
pub fn grain_tile_rgba(dark: bool, strength: &str) -> Vec<u8> {
    let base = if dark { 0.04 } else { 0.035 };
    let opacity = base
        * match strength {
            "rich" => 1.25,
            "vivid" => 1.5,
            _ => 1.0,
        };
    let mut seed: u32 = 0x9E3779B9;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let mut out = Vec::with_capacity(GRAIN_SIDE * GRAIN_SIDE * 4);
    for _ in 0..GRAIN_SIDE * GRAIN_SIDE {
        let v = next() * 2.0 - 1.0;
        let alpha = ((v.abs() * opacity * 255.0).round() as u32).min(255) as u8;
        let ink = if v > 0.0 { alpha } else { 0 };
        out.extend_from_slice(&[ink, ink, ink, alpha]);
    }
    out
}

/// A first gradient for a space: its colour, if it has one,
/// into the hue beside it; Lagoon otherwise, as on the Mac.
pub fn gradient_starting(colour: i32) -> SpaceGradient {
    let from = ["", "Blue", "Green", "Orange", "Red", "Violet"];
    let to = ["", "Violet", "Teal", "Pink", "Amber", "Pink"];
    if colour > 0 && (colour as usize) < from.len() {
        return SpaceGradient::new(vec![
            gradient_swatch(from[colour as usize]),
            gradient_swatch(to[colour as usize]),
        ]);
    }
    gradient_presets()[1].1.clone()
}

fn widget_rules() -> &'static str {
    "window.search-app { background-color: @search-frame; color: @search-ink; }\n\
     box.search-drag { background: none; border: none; box-shadow: none; \
       padding: 0; min-height: 0; }\n\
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
       border-radius: 10px; box-shadow: 0 4px 16px rgba(0,0,0,0.16); padding: 4px 6px 4px 12px; }\
     box.search-portal-bar { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 999px; box-shadow: 0 6px 20px rgba(0,0,0,0.12); padding: 9px 10px 9px 16px; }\
     button.search-portal-open { background-color: @search-ink; color: @search-ground; \
       border-radius: 999px; padding: 5px 11px; font-size: 12px; border: none; }\
     button.search-portal-dismiss { background: transparent; color: @search-muted; \
       border-radius: 999px; padding: 0px; min-width: 18px; min-height: 18px; border: none; }\
     textview.search-mono text { font-family: monospace; font-size: 12px; }\n\
     entry.search-entry-plain { background: transparent; border: none; box-shadow: none; \
       outline: none; color: @search-ink; min-height: 28px; font-size: 13px; }\n\
     entry.search-entry-plain:focus-within { background: transparent; border: none; outline: none; }\n\
     label.search-tab-mark { background-color: @search-greys-tile; color: @search-greys-muted; \
       border-radius: 4px; font-size: 10px; font-weight: 600; min-width: 16px; min-height: 16px; }\n\
     label.search-newtab-label { color: @search-greys-muted; font-size: 13px; }\n\
     label.search-newtab-plus { color: @search-greys-muted; font-size: 15px; min-width: 16px; }\n\
     menubutton.search-door > button { background: transparent; border: none; box-shadow: none; \
       padding: 0; min-height: 26px; min-width: 26px; }\n\
     menubutton.search-door > button:hover { background-color: @search-greys-hover; }\n\
     menubutton.search-door > button:active { background-color: @search-greys-wash; }\n\
     box.search-findbar-card { background-color: @search-ground; border: 1px solid @search-hairline; \
       border-radius: 10px; box-shadow: 0 4px 16px rgba(0,0,0,0.16); padding: 6px; }\n\
     button.search-door { background: transparent; border: none; box-shadow: none; \
       color: @search-ink; min-width: 26px; min-height: 26px; padding: 0; border-radius: 6px; }\n\
     button.search-door:hover { background-color: @search-greys-hover; }\n\
     button.search-door:active { background-color: @search-greys-wash; }\n\
     button.search-helm-door { color: @search-faint; }\n\
     button.search-helm-door:hover { color: @search-ink; }\n\
     box.search-menu-box { padding: 4px; min-width: 168px; }\n\
     button.search-menu-item { padding: 6px 10px; min-height: 28px; }\n\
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
     list.search-tabs > row { color: @search-ink; border-radius: 8px; min-height: 20px; margin: 1px 6px; \
       padding: 5px 7px 5px 11px; border: none; box-shadow: none; }\n\
     list.search-tabs > row:hover { background-color: @search-greys-hover; }\n\
     list.search-tabs > row:selected { background-color: @search-greys-wash; }\n\
     list.search-tabs > row label.search-tab-title { color: @search-greys-muted; font-size: 13px; }\n\
     list.search-tabs > row:selected label.search-tab-title { color: @search-ink; }\n\
     list.search-tabs > row button.search-tab-close { background: transparent; border: none; \
       box-shadow: none; color: @search-greys-muted; min-width: 15px; min-height: 15px; padding: 0; \
       -gtk-icon-size: 12px; }\n\
     list.search-tabs > row button.search-tab-close:hover { color: @search-ink; }\n\
     list.search-tabs > row:not(:hover) button.search-tab-close { opacity: 0; }\n\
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
    fn gradient_hex_round_trips_and_rejects_the_unreadable() {
        for hex in gradient_swatches().iter().map(|(_, hex)| hex.as_str()).chain([
            "#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#7f7f7f", "#4285f5",
        ]) {
            assert_eq!(OkLab::from_hex(hex).unwrap().hex(), hex.to_lowercase(), "{hex}");
        }
        assert!(OkLab::from_hex("#12345").is_none());
        assert!(OkLab::from_hex("#GGGGGG").is_none());
        assert!((OkLab::from_hex("ffffff").unwrap().l - 1.0).abs() < 1e-4);
        assert!((OkLab::from_hex("#000000").unwrap().l).abs() < 1e-4);
        // No leading '#' reads too, as on the Mac.
        assert_eq!(
            OkLab::from_hex("4285F5").unwrap().hex(),
            OkLab::from_hex("#4285f5").unwrap().hex()
        );
    }

    #[test]
    fn gradient_middle_is_no_greyer_than_the_ends() {
        let gradient = SpaceGradient::new(vec!["#4285F5".into(), "#F59E33".into()]);
        let ends = gradient.drawn();
        assert_eq!(OkLab::along(&ends, 0.0).hex(), ends[0].hex());
        assert_eq!(OkLab::along(&ends, 1.0).hex(), ends[1].hex());
        let middle = OkLab::along(&ends, 0.5);
        let plain = OkLab {
            l: (ends[0].l + ends[1].l) / 2.0,
            a: (ends[0].a + ends[1].a) / 2.0,
            b: (ends[0].b + ends[1].b) / 2.0,
        };
        assert!(middle.chroma() >= ends[0].chroma().min(ends[1].chroma()) * 0.99);
        assert!(plain.chroma() < middle.chroma() * 0.5, "a straight mix would have gone grey");
        // Lightness runs evenly from one end to the other.
        let mut last = ends[0].l;
        for step in 1..=20 {
            let l = OkLab::along(&ends, step as f32 / 20.0).l;
            assert!((l - last - (ends[1].l - ends[0].l) / 20.0).abs() < 1e-6, "step {step}");
            last = l;
        }
    }

    #[test]
    fn gradient_stops_are_even_and_close() {
        for (name, preset) in gradient_presets() {
            assert!(preset.usable(), "{name}");
            let stops = preset.stops("subtle", false);
            assert_eq!(stops.len(), SpaceGradient::STOPS, "{name}");
            for pair in stops.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let distance = ((a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)).sqrt();
                assert!(distance < 0.03, "{name} neighbouring stops");
            }
            let css = gradient_css(&preset, "subtle", false).unwrap();
            assert!(css.starts_with("linear-gradient(135deg, "), "{name}: {css}");
            assert_eq!(css.matches('%').count(), SpaceGradient::STOPS, "{name}");
        }
    }

    #[test]
    fn gradient_colours_are_held_to_the_washs_band() {
        for hex in ["#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00", "#00FFFF", "#FF00FF"]
            .iter()
            .copied()
            .chain(gradient_swatches().iter().map(|(_, hex)| hex.as_str()))
        {
            let held = OkLab::from_hex(hex).unwrap().held();
            assert!((0.56..=0.80).contains(&held.l), "{hex}");
            assert!(held.chroma() <= 0.20 + 1e-6, "{hex}");
        }
    }

    #[test]
    fn gradient_presets_and_starting_are_the_macs() {
        let names: Vec<&str> = gradient_presets().iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["Sunrise", "Lagoon", "Orchard", "Dusk", "Glacier", "Ember"]);
        // No colour: Lagoon. A colour: it and the hue beside it.
        assert_eq!(gradient_starting(0), gradient_presets()[1].1);
        let green = gradient_starting(2);
        let swatch = |name: &str| gradient_swatches().into_iter().find(|(n, _)| *n == name).unwrap().1;
        assert_eq!(green.colours, vec![swatch("Green"), swatch("Teal")]);
        assert_eq!(green.angle, SpaceGradient::DEFAULT_ANGLE);
        assert!(!green.grain);
    }

    #[test]
    fn gradient_look_falls_back_to_the_colour() {
        // One readable colour is no gradient: the stylesheet
        // is the colour's wash, as on the Mac.
        let one = SpaceGradient::new(vec!["#4285F5".into()]);
        assert!(!one.usable());
        let sheet = stylesheet_with_look(false, 1, "subtle", Some(&one));
        assert_eq!(sheet, stylesheet_with_wash(false, 1));
        assert!(gradient_css(&one, "subtle", false).is_none());
        // A usable gradient runs across the window.
        let two = SpaceGradient::new(vec!["#4285F5".into(), "#F59E33".into()]);
        let sheet = stylesheet_with_look(false, 1, "subtle", Some(&two));
        assert!(sheet.contains("window.search-app { background-image: linear-gradient(135deg, "));
        assert!(sheet.contains("background-color: transparent;"));
    }

    #[test]
    fn grain_tile_is_the_same_noise_every_time_and_faint() {
        let tile = grain_tile_rgba(false, "subtle");
        assert_eq!(tile.len(), GRAIN_SIDE * GRAIN_SIDE * 4);
        assert_eq!(tile, grain_tile_rgba(false, "subtle"), "the same tile every launch");
        // Half lighter (premultiplied white) and half darker
        // (premultiplied black), all of it faint.
        let (mut lighter, mut darker, mut alpha_sum) = (0usize, 0usize, 0u64);
        for px in tile.chunks_exact(4) {
            if px[3] > 0 {
                alpha_sum += px[3] as u64;
                if px[0] == px[3] {
                    lighter += 1;
                } else if px[0] == 0 {
                    darker += 1;
                }
            }
        }
        assert!(lighter > 1000 && darker > 1000, "both halves present: {lighter} {darker}");
        let mean_alpha = alpha_sum as f32 / (GRAIN_SIDE * GRAIN_SIDE) as f32;
        assert!(mean_alpha < 12.0, "faint: mean alpha {mean_alpha}");
        // Stronger wash, stronger grain, as on the Mac.
        let vivid_sum: u64 = grain_tile_rgba(false, "vivid")
            .iter()
            .skip(3)
            .step_by(4)
            .map(|a| *a as u64)
            .sum();
        let vivid_mean = vivid_sum as f32 / (GRAIN_SIDE * GRAIN_SIDE) as f32;
        assert!(vivid_mean > mean_alpha * 1.4, "vivid grain stronger than subtle");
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
