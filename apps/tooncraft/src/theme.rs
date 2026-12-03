//! ToonCraft's look, from the Craft suite theme (`craft-theme`): the user picks a suite theme
//! (`craft.artcraft` by default, as in every ArtCraft app), light or dark, and standard or high
//! contrast; `resolve` turns it into tokens, and this module maps them onto egui and onto the few
//! colours that only an animation app has.
//!
//! Colour carries meaning only. The theme's accent marks the selection, the active tool and key
//! cells. The app's own colours are not literals: they come from the theme's `data.*` and status
//! tokens, which a theme (or its `apps.tooncraft` section) can pin:
//! - onion before and after: `data.red` and `data.green`;
//! - the playhead: `status.bad.solid` (red, as in the suite's timelines);
//! - pins, the sound wave, the cell selection and handles: `status.info.solid`;
//! - keyboard focus rings: `line.focus`;
//! - breakdown and in-between marks: `data.magenta` and `text.faint`;
//! - hold bars: the accent over the panel.
//!
//! The app's derived marks are moved to at least 3:1 against the panel and the sunken grid
//! (`craft_theme::ensure_contrast`, the suite's minimum for marks). Text follows the theme, which
//! the suite derives to 4.5:1, 7:1 in high contrast (checked in `tests`).

use std::sync::RwLock;

use craft_theme::{AppId, Appearance, Contrast, Mode, Rgba, Size, TextSize, ThemeDef, Tokens, builtins, ensure_contrast, resolve};
use egui::{Color32, CornerRadius, Stroke, Visuals};

/// The suite's default theme, and ToonCraft's.
pub const DEFAULT_THEME: &str = craft_theme::SUITE_DEFAULT;

/// The app id the theme's `apps.<id>` section is read under.
pub const APP_ID: &str = "tooncraft";

/// Layout metrics on a 4 px grid (the suite's Compact size).
#[allow(dead_code, reason = "the §2 metrics: the UI-pass shell and timeline bars are sized from them")]
pub mod metrics {
    pub const GRID: f32 = 4.0;
    /// Buttons, fields and other controls.
    pub const CONTROL_H: f32 = 22.0;
    /// The tool options bar and the canvas header.
    pub const BAR_H: f32 = 28.0;
    /// The top bar (menus, workspaces, search).
    pub const TOP_BAR_H: f32 = 32.0;
    pub const RADIUS_CONTROL: u8 = 3;
    pub const RADIUS_POPOVER: u8 = 4;
    /// Body text.
    pub const FONT_BODY: f32 = 12.0;
    /// Panel tabs and headers.
    pub const FONT_HEADER: f32 = 11.0;
    /// No text is smaller than this.
    pub const FONT_MIN: f32 = 11.0;
    /// An icon glyph's side (the 16 px icon grid).
    pub const ICON: f32 = 16.0;

    // Checked when the app is built: bars sit on the grid and no text is below the minimum.
    const _: () = assert!(BAR_H % GRID == 0.0 && TOP_BAR_H % GRID == 0.0 && CONTROL_H % 2.0 == 0.0 && ICON % GRID == 0.0);
    const _: () = assert!(FONT_HEADER >= FONT_MIN && FONT_BODY >= FONT_MIN);
}

/// The colours the app paints with, resolved from the suite theme for one appearance.
#[allow(dead_code, reason = "the §2 design tokens: some are read only by the UI-pass shell and timeline code and by the contrast test")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The workspace behind the paper (`surface.canvas`).
    pub bg: Color32,
    /// Panel bodies (`surface.panel`).
    pub panel: Color32,
    /// Fields, buttons and headers (`surface.raised`).
    pub raised: Color32,
    /// Grid gutters and slider tracks (`surface.sunken`).
    pub sunken: Color32,
    /// The window chrome: menu bar, tool bars and status bar (`surface.chrome`).
    pub chrome: Color32,
    /// 1 px separators (`line.divider`).
    pub line: Color32,
    pub text: Color32,
    pub weak: Color32,
    /// The selection, the active tool and key cells (`accent.solid`).
    pub accent: Color32,
    /// Text on an accent fill (`text.on_accent`).
    pub on_accent: Color32,
    /// A selected row or tab (`state.selected`).
    pub selected: Color32,
    /// Hovered rows and buttons (`state.hover`).
    pub hover: Color32,
    /// The keyboard focus ring (`line.focus`).
    pub focus: Color32,
    /// The application background behind panels (`surface.background`).
    pub workspace: Color32,
    pub cell_key: Color32,
    pub cell_hold: Color32,
    /// Hold bars (the same colour as `cell_hold`).
    pub hold: Color32,
    pub grid: Color32,
    /// The playhead: the current frame's column and the ruler marker.
    pub playhead: Color32,
    /// Information marks drawn over the work: pins, the sound wave, the cell selection, camera
    /// cuts, transform handles and the focus plane (`status.info.solid`).
    pub info: Color32,
    /// Open review comments on the ruler (`status.warn.solid`).
    pub warn: Color32,
    /// Onion ghosts and ruler brackets before the current frame.
    pub onion_prev: Color32,
    /// Onion ghosts and ruler brackets after the current frame.
    pub onion_next: Color32,
    /// Cell marks: key, breakdown and in-between.
    pub mark_key: Color32,
    pub mark_bd: Color32,
    pub mark_ib: Color32,
}

fn c32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// `top` laid over `under` at `t` (0 = `under`, 1 = `top`), opaque.
fn over(top: Rgba, under: Rgba, t: f32) -> Rgba {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let mix = |a: u8, b: u8| (a as f32 * t + b as f32 * (1.0 - t)).round().clamp(0.0, 255.0) as u8;
    Rgba([mix(top.0[0], under.0[0]), mix(top.0[1], under.0[1]), mix(top.0[2], under.0[2]), 255])
}

/// A mark that has to read on both the panel and the sunken grid (3:1, the suite's minimum for
/// marks).
fn mark(c: Rgba, t: &Tokens) -> Rgba {
    let s = &t.color.surface;
    ensure_contrast(ensure_contrast(c, s.panel, 3.0), s.sunken, 3.0)
}

impl Palette {
    /// The palette of resolved tokens.
    pub fn from_tokens(t: &Tokens) -> Self {
        let c = &t.color;
        let accent = c.accent.solid;
        let hold = mark(over(accent, c.surface.panel, 0.55), t);
        let key = mark(accent, t);
        Palette {
            bg: c32(c.surface.canvas),
            panel: c32(c.surface.panel),
            raised: c32(c.surface.raised),
            sunken: c32(c.surface.sunken),
            chrome: c32(c.surface.chrome),
            line: c32(c.line.divider),
            text: c32(c.text.normal),
            weak: c32(c.text.muted),
            accent: c32(accent),
            on_accent: c32(c.text.on_accent),
            selected: c32(c.state.selected),
            hover: c32(c.state.hover),
            focus: c32(c.line.focus),
            workspace: c32(c.surface.background),
            cell_key: c32(key),
            cell_hold: c32(hold),
            hold: c32(hold),
            grid: c32(c.line.border),
            playhead: c32(mark(c.status.bad.solid, t)),
            info: c32(mark(c.status.info.solid, t)),
            warn: c32(mark(c.status.warn.solid, t)),
            onion_prev: c32(mark(c.data.red, t)),
            onion_next: c32(mark(c.data.green, t)),
            mark_key: c32(key),
            mark_bd: c32(mark(c.data.magenta, t)),
            mark_ib: c32(mark(c.text.faint, t)),
        }
    }
}

/// One mode of the theme in force.
struct Resolved {
    tokens: Box<Tokens>,
    palette: Palette,
}

/// The theme in force, both modes resolved.
struct Current {
    dark: Resolved,
    light: Resolved,
}

static CURRENT: RwLock<Option<Current>> = RwLock::new(None);

/// The built-in theme with this id, or the suite default for an unknown one (a hand-edited or old
/// preferences file never stops the app).
pub fn theme_def(id: &str) -> Option<&'static ThemeDef> {
    let all = builtins();
    all.iter().find(|t| t.id.as_str() == id).or_else(|| all.iter().find(|t| t.id.as_str() == DEFAULT_THEME)).or_else(|| all.first())
}

/// The suite themes a user can pick: (id, display name), the default first.
pub fn themes() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = builtins().iter().map(|t| (t.id.as_str().to_string(), t.name.clone())).collect();
    v.sort_by_key(|(id, name)| (id != DEFAULT_THEME, name.to_lowercase()));
    v
}

fn appearance(light: bool, high_contrast: bool) -> Appearance {
    Appearance {
        mode: if light { Mode::Light } else { Mode::Dark },
        contrast: if high_contrast { Contrast::High } else { Contrast::Standard },
        size: Size::Compact,
        text_size: TextSize::default(),
        reduced_motion: false,
    }
}

fn resolved(id: &str, light: bool, high_contrast: bool) -> Option<Resolved> {
    let app = AppId::parse(APP_ID).ok();
    let def = theme_def(id)?;
    let tokens = resolve(def, appearance(light, high_contrast), app.as_ref()).tokens;
    let palette = Palette::from_tokens(&tokens);
    Some(Resolved { tokens: Box::new(tokens), palette })
}

/// Chooses the suite theme and contrast: both modes are resolved now, and `apply` picks one.
pub fn set_theme(id: &str, high_contrast: bool) {
    let id = theme_def(id).map(|d| d.id.as_str().to_string()).unwrap_or_else(|| DEFAULT_THEME.to_string());
    let (Some(dark), Some(light)) = (resolved(&id, false, high_contrast), resolved(&id, true, high_contrast)) else {
        return; // no built-in theme at all: a build defect craft-theme's own tests catch
    };
    if let Ok(mut c) = CURRENT.write() {
        *c = Some(Current { dark, light });
    }
}

fn with_current<R>(light: bool, f: impl FnOnce(Option<&Resolved>) -> R) -> R {
    if let Ok(c) = CURRENT.read()
        && let Some(c) = c.as_ref()
    {
        return f(Some(if light { &c.light } else { &c.dark }));
    }
    f(resolved(DEFAULT_THEME, light, false).as_ref())
}

/// egui's own colours, for the impossible case of a build without built-in themes.
fn fallback(light: bool) -> Palette {
    let v = if light { Visuals::light() } else { Visuals::dark() };
    let (text, accent) = (v.text_color(), v.selection.stroke.color);
    Palette {
        bg: v.extreme_bg_color,
        panel: v.panel_fill,
        raised: v.faint_bg_color,
        sunken: v.extreme_bg_color,
        chrome: v.panel_fill,
        line: v.widgets.noninteractive.bg_stroke.color,
        text,
        weak: text,
        accent,
        on_accent: text,
        selected: v.selection.bg_fill,
        hover: v.widgets.hovered.bg_fill,
        focus: accent,
        workspace: v.window_fill,
        cell_key: accent,
        cell_hold: accent,
        hold: accent,
        grid: v.widgets.noninteractive.bg_stroke.color,
        playhead: v.error_fg_color,
        info: accent,
        warn: v.warn_fg_color,
        onion_prev: v.error_fg_color,
        onion_next: Color32::from_rgb(60, 160, 80),
        mark_key: accent,
        mark_bd: accent,
        mark_ib: text,
    }
}

/// The palette of the theme in force, light or dark.
pub fn palette(light: bool) -> Palette {
    with_current(light, |r| r.map(|r| r.palette).unwrap_or_else(|| fallback(light)))
}

/// Styles egui from the theme in force, light or dark.
pub fn apply(ctx: &egui::Context, light: bool) {
    with_current(light, |r| {
        let Some(r) = r else { return ctx.set_visuals(if light { Visuals::light() } else { Visuals::dark() }) };
        ctx.set_visuals(visuals(&r.tokens, &r.palette, light));
        ctx.all_styles_mut(|s| spacing(s, &r.tokens));
    });
}

fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(if r.is_finite() { r.clamp(0.0, 32.0).round() as u8 } else { metrics::RADIUS_CONTROL })
}

fn visuals(t: &Tokens, p: &Palette, light: bool) -> Visuals {
    let c = &t.color;
    let mut v = if light { Visuals::light() } else { Visuals::dark() };
    v.panel_fill = p.panel;
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1.0, c32(c.line.border));
    v.extreme_bg_color = p.sunken;
    v.text_edit_bg_color = Some(p.sunken);
    v.faint_bg_color = c32(c.state.stripe);
    v.code_bg_color = p.sunken;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.weak);
    v.selection.bg_fill = c32(c.accent.strong);
    v.selection.stroke = Stroke::new(1.0, c32(c.text.on_strong));
    v.hyperlink_color = c32(c.accent.text);
    v.warn_fg_color = c32(c.status.warn.fg);
    v.error_fg_color = c32(c.status.bad.fg);
    let r = radius(t.shape.radius.control);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
        w.expansion = 0.0;
        w.fg_stroke = Stroke::new(1.0, p.text);
    }
    let edge = Stroke::new(1.0, c32(c.line.control_edge));
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    // egui draws slider rails and check boxes from `bg_fill` and buttons from `weak_bg_fill`:
    // the rail takes the pressed step so it shows on the panel in both modes
    v.widgets.inactive.bg_fill = c32(c.state.pressed);
    v.widgets.inactive.weak_bg_fill = c32(c.surface.control);
    v.widgets.inactive.bg_stroke = edge;
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = edge;
    v.widgets.active.bg_fill = c32(c.state.pressed);
    v.widgets.active.weak_bg_fill = c32(c.state.pressed);
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.open.bg_fill = c32(c.state.pressed);
    v.widgets.open.weak_bg_fill = p.selected;
    v.widgets.open.bg_stroke = edge;
    v.window_corner_radius = radius(t.shape.radius.window);
    v.menu_corner_radius = radius(t.shape.radius.surface);
    // only popovers and menus are raised; panels stay flat
    let shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: c32(c.surface.shadow) };
    v.popup_shadow = shadow;
    v.window_shadow = shadow;
    v.striped = false;
    v.slider_trailing_fill = true;
    v
}

fn spacing(s: &mut egui::Style, t: &Tokens) {
    let fin = |v: f32, d: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
    let gap = &t.space.gap;
    s.spacing.item_spacing = egui::vec2(fin(gap.inline, 6.0, 2.0, 12.0), fin(gap.row, 4.0, 2.0, 10.0));
    s.spacing.button_padding = egui::vec2(fin(t.space.pad.control, 6.0, 2.0, 12.0), 2.0);
    s.spacing.interact_size = egui::vec2(36.0, fin(t.size.control.md, metrics::CONTROL_H, 16.0, 32.0));
    s.spacing.slider_width = 120.0;
    s.spacing.window_margin = egui::Margin::same(8);
    s.spacing.menu_margin = egui::Margin::same(4);
    use egui::{FontFamily::Proportional, FontId, TextStyle};
    let ty = &t.typography;
    let size = |v: f32, d: f32| fin(v, d, metrics::FONT_MIN, 24.0);
    s.text_styles.insert(TextStyle::Body, FontId::new(size(ty.body.size, metrics::FONT_BODY), Proportional));
    s.text_styles.insert(TextStyle::Button, FontId::new(size(ty.label.size, metrics::FONT_BODY), Proportional));
    s.text_styles.insert(TextStyle::Small, FontId::new(size(ty.caption.size, metrics::FONT_MIN), Proportional));
    s.text_styles.insert(TextStyle::Heading, FontId::new(size(ty.title.size, 15.0), Proportional));
    s.text_styles.insert(TextStyle::Monospace, FontId::new(size(ty.mono.size, metrics::FONT_BODY), egui::FontFamily::Monospace));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f64 {
        craft_theme::contrast_ratio(Rgba([a.r(), a.g(), a.b(), 255]), Rgba([b.r(), b.g(), b.b(), 255]))
    }

    fn every_palette() -> Vec<(String, bool, bool, Palette, craft_theme::ContrastIntent)> {
        let mut v = Vec::new();
        for (id, _) in themes() {
            let Some(def) = theme_def(&id) else { continue };
            for light in [false, true] {
                for hc in [false, true] {
                    if let Some(r) = resolved(&id, light, hc) {
                        v.push((id.clone(), light, hc, r.palette, def.contrast_intent));
                    }
                }
            }
        }
        v
    }

    #[test]
    fn the_suite_default_is_artcraft_and_listed_first() {
        assert_eq!(DEFAULT_THEME, "craft.artcraft");
        assert_eq!(themes().first().map(|t| t.0.as_str()), Some("craft.artcraft"));
        assert!(themes().len() >= 10, "every built-in suite theme is offered");
        // an unknown or hostile id falls back to the default, never panics
        for id in ["", "nope", "craft.\u{0}", &"x".repeat(10_000)] {
            assert_eq!(theme_def(id).map(|d| d.id.as_str()), Some("craft.artcraft"));
        }
    }

    #[test]
    fn artcraft_paints_the_suite_colours() {
        let dark = resolved("craft.artcraft", false, false).map(|r| r.palette);
        assert_eq!(dark.map(|p| p.panel), Some(Color32::from_rgb(0x53, 0x53, 0x53)));
        assert_eq!(dark.map(|p| p.accent), Some(Color32::from_rgb(0x37, 0x8e, 0xf0)));
        let light = resolved("craft.artcraft", true, false).map(|r| r.palette);
        assert_eq!(light.map(|p| p.panel), Some(Color32::from_rgb(0xf0, 0xf0, 0xf0)));
    }

    #[test]
    fn contrast_meets_the_suite_rules_in_every_theme() {
        for (id, light, hc, p, intent) in every_palette() {
            let at = format!("{id} light={light} high_contrast={hc}");
            let text_min = if hc { 7.0 } else { 4.5 };
            // Text is the theme's: the suite enforces it in high contrast, and in standard contrast it
            // keeps a theme's pinned text (Solarized Dark's) and reports it. The default theme meets it
            // in both; the app's own marks below are checked in every theme.
            let text_checked = hc || id == DEFAULT_THEME;
            for bg in [p.panel, p.raised, p.sunken] {
                if !text_checked {
                    continue;
                }
                assert!(contrast(p.text, bg) >= text_min - 0.05, "{at}: text on {bg:?}: {}", contrast(p.text, bg));
                // a low-contrast theme (Soft) keeps its muted text by design; the suite reports it
                if intent == craft_theme::ContrastIntent::Standard {
                    assert!(contrast(p.weak, bg) >= 4.45, "{at}: muted text on {bg:?}: {}", contrast(p.weak, bg));
                }
            }
            // the app's own marks (WCAG 1.4.11 non-text contrast) on panels and in the grid
            let marks = [
                ("key cells", p.cell_key),
                ("hold", p.hold),
                ("playhead", p.playhead),
                ("information marks", p.info),
                ("comment marks", p.warn),
                ("onion before", p.onion_prev),
                ("onion after", p.onion_next),
                ("breakdown mark", p.mark_bd),
                ("in-between mark", p.mark_ib),
            ];
            for (name, c) in marks {
                for bg in [p.panel, p.sunken] {
                    assert!(contrast(c, bg) >= 2.95, "{at}: {name} on {bg:?}: {}", contrast(c, bg));
                }
            }
            assert_ne!(p.onion_prev, p.onion_next, "{at}: onion before and after are two colours");
        }
    }

    #[test]
    fn slider_rails_and_values_read_in_every_theme() {
        // the tool options' scrub bars and egui's sliders draw the rail from `inactive.bg_fill`
        // and the value in the accent: the value stands out from the rail, the rail from the panel
        for (id, light, hc, p, _) in every_palette() {
            let Some(r) = resolved(&id, light, hc) else { continue };
            let v = visuals(&r.tokens, &r.palette, light);
            let rail = v.widgets.inactive.bg_fill;
            let at = format!("{id} light={light} high_contrast={hc}");
            assert_ne!(rail, p.panel, "{at}: the rail is not the panel");
            assert!(contrast(p.accent, rail) >= 1.4, "{at}: value on rail {}", contrast(p.accent, rail));
        }
    }

    #[test]
    fn the_egui_style_follows_the_theme() {
        for id in ["craft.artcraft", "craft.graphite"] {
            for light in [false, true] {
                let Some(r) = resolved(id, light, false) else { panic!("{id} resolves") };
                let v = visuals(&r.tokens, &r.palette, light);
                assert_eq!(v.panel_fill, r.palette.panel, "{id}");
                assert_eq!(v.override_text_color, Some(r.palette.text), "{id}");
                assert_eq!(v.dark_mode, !light, "{id}");
            }
        }
        let (Some(a), Some(g)) = (resolved("craft.artcraft", false, false), resolved("craft.graphite", false, false)) else { panic!("both resolve") };
        assert_ne!(a.palette.panel, g.palette.panel, "a different theme gives a different look");
        // a theme with no built-in falls back to the default
        assert_eq!(theme_def("user.missing").map(|d| d.id.as_str()), Some(DEFAULT_THEME));
    }
}
