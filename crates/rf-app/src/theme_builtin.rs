//! Built-in Themes & Visual Profiles for Vanta
//!
//! Provides three complete, zero-download built-in themes:
//! 1. `MacOs` — macOS File Explorer (Finder-inspired light & dark surfaces, traffic-light accents,
//!    rounded pills, refined toolbar & sidebar spacing)
//! 2. `LiquidGlass` — More Liquid Glass (deeply translucent layered glass, specular highlights,
//!    refraction-inspired rims, fluid transitions with reduced-motion support)
//! 3. `BlackWhiteGlass` — Black & White Full Glass (deep black glass in dark mode, highly
//!    transparent white glass with crisp white outlines & reflections in light mode)

use gpui_kit::{BoxShadow, Div, Hsla, Styled, hsla, px};

use crate::theme::{Palette, hex, hexa};
use crate::theme_custom::CssVariables;
use crate::theme_manager::BuiltinTheme;

/// Extended visual profile applied across Vanta's UI chrome (radii, borders, glass reflections,
/// animation timings, macOS traffic-light chrome) beyond base `Palette` colors.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinVisualProfile {
    pub radius: f32,
    pub radius_sm: f32,
    pub glass_blur: f32,
    pub glass_opacity: f32,
    pub transition_ms: u32,
    pub macos_chrome: bool,
    pub glass_highlights: bool,
    pub glass_highlight_alpha: f32,
    pub glass_border_alpha: f32,
    pub white_outline_glass: bool,
    pub sidebar_width_hint: f32,
    pub toolbar_height_hint: f32,
}

impl Default for BuiltinVisualProfile {
    fn default() -> Self {
        Self {
            radius: 8.0,
            radius_sm: 6.0,
            glass_blur: 0.0,
            glass_opacity: 1.0,
            transition_ms: 150,
            macos_chrome: false,
            glass_highlights: false,
            glass_highlight_alpha: 0.0,
            glass_border_alpha: 0.08,
            white_outline_glass: false,
            sidebar_width_hint: 220.0,
            toolbar_height_hint: 44.0,
        }
    }
}

/// Apply a built-in theme override so `Palette::for_window` and UI chrome reflect it immediately.
pub fn apply_builtin_theme(theme: BuiltinTheme) {
    crate::settings::set_builtin_theme_override(Some(theme));
}

/// Return the currently active built-in theme override, if any.
pub fn builtin_theme_override() -> Option<BuiltinTheme> {
    current_builtin_theme()
}

/// Clear the built-in theme override (returns to Vanta's standard theme).
pub fn clear_builtin_theme() {
    crate::settings::set_builtin_theme_override(None);
}

/// Convert u8 stored in atomic (`0 = none, 1 = MacOs, 2 = LiquidGlass, 3 = BlackWhiteGlass`).
pub fn builtin_theme_from_u8(val: u8) -> Option<BuiltinTheme> {
    match val {
        1 => Some(BuiltinTheme::MacOs),
        2 => Some(BuiltinTheme::LiquidGlass),
        3 => Some(BuiltinTheme::BlackWhiteGlass),
        _ => None,
    }
}

/// Current active built-in theme (returns `None` when a custom CSS theme or Default Vanta is active).
pub fn current_builtin_theme() -> Option<BuiltinTheme> {
    builtin_theme_from_u8(crate::settings::builtin_theme_override())
}

/// Visual profile for a built-in theme (accounting for dark/light + reduced-motion setting).
pub fn visual_profile(theme: BuiltinTheme, dark: bool, reduced_motion: bool, glass_effects: bool) -> BuiltinVisualProfile {
    let ms = |base: u32| if reduced_motion { 0 } else { base };
    match theme {
        BuiltinTheme::MacOs => BuiltinVisualProfile {
            radius: 10.0,
            radius_sm: 7.0,
            glass_blur: if glass_effects { 22.0 } else { 0.0 },
            glass_opacity: if dark { 0.78 } else { 0.84 },
            transition_ms: ms(180),
            macos_chrome: true,
            glass_highlights: glass_effects,
            glass_highlight_alpha: if dark { 0.08 } else { 0.45 },
            glass_border_alpha: if dark { 0.11 } else { 0.10 },
            white_outline_glass: false,
            sidebar_width_hint: 236.0,
            toolbar_height_hint: 44.0,
        },
        BuiltinTheme::LiquidGlass => BuiltinVisualProfile {
            radius: 14.0,
            radius_sm: 9.0,
            glass_blur: if glass_effects { 38.0 } else { 8.0 },
            glass_opacity: if dark { 0.42 } else { 0.36 },
            transition_ms: ms(240),
            macos_chrome: false,
            glass_highlights: glass_effects,
            glass_highlight_alpha: if glass_effects {
                if dark { 0.16 } else { 0.52 }
            } else {
                0.04
            },
            glass_border_alpha: if dark { 0.18 } else { 0.24 },
            white_outline_glass: false,
            sidebar_width_hint: 244.0,
            toolbar_height_hint: 46.0,
        },
        BuiltinTheme::BlackWhiteGlass => BuiltinVisualProfile {
            radius: 10.0,
            radius_sm: 6.0,
            glass_blur: if glass_effects { 32.0 } else { 6.0 },
            glass_opacity: if dark { 0.52 } else { 0.22 },
            transition_ms: ms(160),
            macos_chrome: false,
            glass_highlights: glass_effects,
            glass_highlight_alpha: if dark { 0.20 } else { 0.65 },
            glass_border_alpha: if dark { 0.22 } else { 0.55 },
            white_outline_glass: true,
            sidebar_width_hint: 232.0,
            toolbar_height_hint: 44.0,
        },
    }
}

/// Active visual profile if a built-in theme is active (or CSS-driven profile overrides).
pub fn active_visual_profile(dark: bool) -> Option<BuiltinVisualProfile> {
    let theme = current_builtin_theme()?;
    let reduced = !crate::settings::animations() || crate::settings::theme_reduced_motion();
    let glass = crate::settings::theme_glass_effects();
    Some(visual_profile(theme, dark, reduced, glass))
}

/// Specular top-edge highlight & glass border helper for containers/cards/toolbars.
pub fn decorate_glass_surface(el: Div, p: &Palette, radius_px: f32) -> Div {
    let Some(prof) = active_visual_profile(p.dark) else {
        return el;
    };
    let mut el = el.rounded(px(radius_px));
    if prof.white_outline_glass {
        let rim = if p.dark {
            hsla(0.0, 0.0, 1.0, prof.glass_border_alpha)
        } else {
            // Crisp bright white outline + subtle shadow so transparent white glass pops cleanly
            hsla(0.0, 0.0, 1.0, 0.72)
        };
        el = el.border_1().border_color(rim).shadow(vec![
            BoxShadow::new(px(0.), px(6.), hsla(0., 0., 0., if p.dark { 0.45 } else { 0.12 }))
                .blur_radius(px(18.)),
        ]);
    } else if prof.glass_highlights {
        let rim = if p.dark {
            hsla(0.0, 0.0, 1.0, prof.glass_border_alpha)
        } else {
            hsla(0.0, 0.0, 1.0, 0.55)
        };
        el = el.border_1().border_color(rim).shadow(vec![
            BoxShadow::new(px(0.), px(4.), hsla(0., 0., 0., if p.dark { 0.28 } else { 0.08 }))
                .blur_radius(px(14.)),
        ]);
    }
    el
}

/// Top-edge specular sheen strip inside a `relative()` glass container.
pub fn glass_specular_strip(p: &Palette, radius_px: f32) -> Option<Div> {
    let prof = active_visual_profile(p.dark)?;
    if !prof.glass_highlights {
        return None;
    }
    let alpha = prof.glass_highlight_alpha;
    Some(
        gpui_kit::div()
            .absolute()
            .top_0()
            .left(px(radius_px * 0.4))
            .right(px(radius_px * 0.4))
            .h(px(1.))
            .bg(hsla(0.0, 0.0, 1.0, alpha)),
    )
}

/// Generate `:root` CSS variables for a built-in theme.
pub fn builtin_theme_css_variables(theme: BuiltinTheme) -> CssVariables {
    let mut vars = CssVariables::new();
    match theme {
        BuiltinTheme::MacOs => {
            vars.insert("--vanta-theme".into(), "macos".into());
            vars.insert("--vanta-accent".into(), "#007AFF".into());
            vars.insert("--vanta-accent-text".into(), "#FFFFFF".into());
            vars.insert("--vanta-window-bg".into(), "rgba(245, 245, 247, 0.84)".into());
            vars.insert("--vanta-sidebar-bg".into(), "rgba(235, 235, 240, 0.72)".into());
            vars.insert("--vanta-content-bg".into(), "rgba(255, 255, 255, 0.90)".into());
            vars.insert("--vanta-card-bg".into(), "#FFFFFF".into());
            vars.insert("--vanta-text".into(), "#1D1D1F".into());
            vars.insert("--vanta-text-secondary".into(), "#6E6E73".into());
            vars.insert("--vanta-border".into(), "rgba(0, 0, 0, 0.10)".into());
            vars.insert("--vanta-radius".into(), "10px".into());
            vars.insert("--vanta-radius-sm".into(), "7px".into());
            vars.insert("--vanta-glass-blur".into(), "22px".into());
            vars.insert("--vanta-glass-opacity".into(), "0.84".into());
            vars.insert("--vanta-transition".into(), "180ms".into());
            vars.insert("--vanta-sidebar-width".into(), "236px".into());
            vars.insert("--vanta-toolbar-height".into(), "44px".into());
            vars.insert("--vanta-liquid".into(), "true".into());
        }
        BuiltinTheme::LiquidGlass => {
            vars.insert("--vanta-theme".into(), "liquid-glass".into());
            vars.insert("--vanta-accent".into(), "#FF7900".into());
            vars.insert("--vanta-accent-text".into(), "#FFFFFF".into());
            vars.insert("--vanta-window-bg".into(), "rgba(16, 16, 20, 0.42)".into());
            vars.insert("--vanta-sidebar-bg".into(), "rgba(24, 24, 30, 0.34)".into());
            vars.insert("--vanta-content-bg".into(), "rgba(20, 20, 26, 0.48)".into());
            vars.insert("--vanta-card-bg".into(), "rgba(28, 28, 34, 0.78)".into());
            vars.insert("--vanta-text".into(), "#FFFFFF".into());
            vars.insert("--vanta-text-secondary".into(), "rgba(255, 255, 255, 0.70)".into());
            vars.insert("--vanta-border".into(), "rgba(255, 255, 255, 0.18)".into());
            vars.insert("--vanta-radius".into(), "14px".into());
            vars.insert("--vanta-radius-sm".into(), "9px".into());
            vars.insert("--vanta-glass-blur".into(), "38px".into());
            vars.insert("--vanta-glass-opacity".into(), "0.42".into());
            vars.insert("--vanta-transition".into(), "240ms".into());
            vars.insert("--vanta-sidebar-width".into(), "244px".into());
            vars.insert("--vanta-toolbar-height".into(), "46px".into());
            vars.insert("--vanta-liquid".into(), "true".into());
        }
        BuiltinTheme::BlackWhiteGlass => {
            vars.insert("--vanta-theme".into(), "black-white-glass".into());
            vars.insert("--vanta-accent".into(), "#FFFFFF".into());
            vars.insert("--vanta-accent-text".into(), "#000000".into());
            vars.insert("--vanta-window-bg".into(), "rgba(0, 0, 0, 0.52)".into());
            vars.insert("--vanta-sidebar-bg".into(), "rgba(0, 0, 0, 0.36)".into());
            vars.insert("--vanta-content-bg".into(), "rgba(0, 0, 0, 0.62)".into());
            vars.insert("--vanta-card-bg".into(), "rgba(10, 10, 10, 0.86)".into());
            vars.insert("--vanta-text".into(), "#FFFFFF".into());
            vars.insert("--vanta-text-secondary".into(), "rgba(255, 255, 255, 0.68)".into());
            vars.insert("--vanta-border".into(), "rgba(255, 255, 255, 0.22)".into());
            vars.insert("--vanta-radius".into(), "10px".into());
            vars.insert("--vanta-radius-sm".into(), "6px".into());
            vars.insert("--vanta-glass-blur".into(), "32px".into());
            vars.insert("--vanta-glass-opacity".into(), "0.52".into());
            vars.insert("--vanta-transition".into(), "160ms".into());
            vars.insert("--vanta-sidebar-width".into(), "232px".into());
            vars.insert("--vanta-toolbar-height".into(), "44px".into());
            vars.insert("--vanta-liquid".into(), "true".into());
        }
    }
    vars
}

/// Exportable full CSS representation of a built-in theme (users can duplicate and customize it!).
pub fn builtin_theme_css(theme: BuiltinTheme) -> String {
    match theme {
        BuiltinTheme::MacOs => r#"/* Vanta Built-in Theme: macOS File Explorer (Finder-inspired) */
:root {
  --vanta-accent: #007AFF;
  --vanta-accent-text: #FFFFFF;
  --vanta-window-bg: rgba(245, 245, 247, 0.84);
  --vanta-sidebar-bg: rgba(235, 235, 240, 0.72);
  --vanta-content-bg: rgba(255, 255, 255, 0.90);
  --vanta-card-bg: #FFFFFF;
  --vanta-text: #1D1D1F;
  --vanta-text-secondary: #6E6E73;
  --vanta-border: rgba(0, 0, 0, 0.10);
  --vanta-radius: 10px;
  --vanta-radius-sm: 7px;
  --vanta-glass-blur: 22px;
  --vanta-transition: 180ms;
  --vanta-liquid: true;
}

.vanta-window:dark {
  background: rgba(30, 30, 32, 0.84);
  color: #F5F5F7;
}

.vanta-sidebar {
  border-radius: 10px;
  padding: 6px;
}

.vanta-tab.active {
  background: rgba(255, 255, 255, 0.88);
  border-radius: 8px;
}

.vanta-file-item {
  border-radius: 7px;
}

.vanta-file-item:selected {
  background: rgba(0, 122, 255, 0.16);
  border: 1px solid rgba(0, 122, 255, 0.55);
}
"#.to_string(),
        BuiltinTheme::LiquidGlass => r#"/* Vanta Built-in Theme: More Liquid Glass */
:root {
  --vanta-accent: #FF7900;
  --vanta-accent-text: #FFFFFF;
  --vanta-window-bg: rgba(16, 16, 20, 0.42);
  --vanta-sidebar-bg: rgba(24, 24, 30, 0.34);
  --vanta-content-bg: rgba(20, 20, 26, 0.48);
  --vanta-card-bg: rgba(28, 28, 34, 0.78);
  --vanta-text: #FFFFFF;
  --vanta-text-secondary: rgba(255, 255, 255, 0.72);
  --vanta-border: rgba(255, 255, 255, 0.18);
  --vanta-radius: 14px;
  --vanta-radius-sm: 9px;
  --vanta-glass-blur: 38px;
  --vanta-glass-opacity: 0.42;
  --vanta-transition: 240ms;
  --vanta-liquid: true;
}

.vanta-window:light {
  background: rgba(245, 246, 250, 0.38);
  color: #1A1A1E;
}

.vanta-toolbar,
.vanta-addressbar,
.vanta-context-menu,
.vanta-dialog {
  border: 1px solid rgba(255, 255, 255, 0.22);
  border-radius: 14px;
  box-shadow: 0 10px 32px rgba(0, 0, 0, 0.28);
}

.vanta-file-item:hover {
  background: rgba(255, 121, 0, 0.12);
}

.vanta-file-item:selected {
  background: rgba(255, 121, 0, 0.22);
  border: 1px solid rgba(255, 121, 0, 0.70);
}
"#.to_string(),
        BuiltinTheme::BlackWhiteGlass => r#"/* Vanta Built-in Theme: Black & White Full Glass */
:root {
  --vanta-accent: #FFFFFF;
  --vanta-accent-text: #000000;
  --vanta-window-bg: rgba(0, 0, 0, 0.52);
  --vanta-sidebar-bg: rgba(0, 0, 0, 0.36);
  --vanta-content-bg: rgba(0, 0, 0, 0.62);
  --vanta-card-bg: rgba(10, 10, 10, 0.86);
  --vanta-text: #FFFFFF;
  --vanta-text-secondary: rgba(255, 255, 255, 0.68);
  --vanta-border: rgba(255, 255, 255, 0.24);
  --vanta-radius: 10px;
  --vanta-radius-sm: 6px;
  --vanta-glass-blur: 32px;
  --vanta-transition: 160ms;
  --vanta-liquid: true;
}

.vanta-window:light {
  background: rgba(255, 255, 255, 0.22);
  color: #000000;
  border: 1px solid rgba(255, 255, 255, 0.72);
}

.vanta-sidebar,
.vanta-toolbar,
.vanta-context-menu,
.vanta-dialog {
  border: 1px solid rgba(255, 255, 255, 0.26);
  box-shadow: 0 8px 28px rgba(0, 0, 0, 0.45);
}

.vanta-file-item:selected {
  background: rgba(255, 255, 255, 0.16);
  border: 1px solid rgba(255, 255, 255, 0.82);
}
"#.to_string(),
    }
}

/// Apply built-in theme palette modifications on top of light/dark base palette.
pub fn modify_palette_for_builtin(palette: &mut Palette, theme: BuiltinTheme) {
    match theme {
        BuiltinTheme::MacOs => apply_macos_theme(palette),
        BuiltinTheme::LiquidGlass => apply_liquid_glass_theme(palette),
        BuiltinTheme::BlackWhiteGlass => apply_black_white_glass_theme(palette),
    }
}

fn apply_macos_theme(palette: &mut Palette) {
    if palette.dark {
        palette.window_bg = hexa(0x1E1E20, 0.62);
        palette.titlebar_bg = hexa(0x1C1C1E, 0.0);
        palette.sidebar_bg = hexa(0x252528, 0.22);
        palette.content_bg = hexa(0x1A1A1C, 0.70);
        palette.address_bg = hexa(0x2C2C2E, 0.55);
        palette.toolbar_bg = hexa(0x242426, 0.20);
        palette.card_bg = hexa(0x28282B, 0.94);
        palette.bar_bg = hexa(0x222225, 0.65);
        palette.tile_bg = hexa(0xFFFFFF, 0.05);
        palette.tile_hover = hexa(0xFFFFFF, 0.09);
        palette.border = hexa(0xFFFFFF, 0.10);
        palette.divider = hexa(0xFFFFFF, 0.08);
        palette.text = hexa(0xF5F5F7, 0.95);
        palette.text_secondary = hexa(0xAEAEB2, 0.85);
        palette.text_tertiary = hexa(0x8E8E93, 0.65);
        palette.accent = hex(0x0A84FF);
        palette.accent_text = hex(0xFFFFFF);
        palette.hover = hexa(0xFFFFFF, 0.06);
        palette.pressed = hexa(0xFFFFFF, 0.11);
        palette.selection = hexa(0x0A84FF, 0.20);
        palette.selection_border = hexa(0x0A84FF, 0.65);
        palette.tab_active = hexa(0xFFFFFF, 0.09);
        palette.danger = hex(0xFF453A);
    } else {
        palette.window_bg = hexa(0xF5F5F7, 0.58);
        palette.titlebar_bg = hexa(0xEBEBED, 0.0);
        palette.sidebar_bg = hexa(0xEAEAEF, 0.35);
        palette.content_bg = hexa(0xFFFFFF, 0.78);
        palette.address_bg = hexa(0xFFFFFF, 0.70);
        palette.toolbar_bg = hexa(0xF5F5F7, 0.25);
        palette.card_bg = hexa(0xFFFFFF, 0.96);
        palette.bar_bg = hexa(0xF2F2F7, 0.72);
        palette.tile_bg = hexa(0xFFFFFF, 0.78);
        palette.tile_hover = hexa(0xF2F2F7, 0.78);
        palette.border = hexa(0x000000, 0.09);
        palette.divider = hexa(0x000000, 0.07);
        palette.text = hexa(0x1D1D1F, 0.94);
        palette.text_secondary = hexa(0x6E6E73, 0.88);
        palette.text_tertiary = hexa(0x86868B, 0.65);
        palette.accent = hex(0x007AFF);
        palette.accent_text = hex(0xFFFFFF);
        palette.hover = hexa(0x000000, 0.045);
        palette.pressed = hexa(0x000000, 0.08);
        palette.selection = hexa(0x007AFF, 0.14);
        palette.selection_border = hexa(0x007AFF, 0.60);
        palette.tab_active = hexa(0xFFFFFF, 0.86);
        palette.danger = hex(0xFF3B30);
    }
    palette.liquid = true;
}

fn apply_liquid_glass_theme(palette: &mut Palette) {
    let glass_effects = crate::settings::theme_glass_effects();
    let base_alpha_scale: f32 = if glass_effects { 1.0 } else { 1.35 };
    if palette.dark {
        palette.window_bg = hexa(0x101014, (0.34 * base_alpha_scale).min(0.85));
        palette.titlebar_bg = hexa(0x0C0C10, 0.0);
        palette.sidebar_bg = hexa(0x16161C, (0.20 * base_alpha_scale).min(0.65));
        palette.content_bg = hexa(0x121218, (0.40 * base_alpha_scale).min(0.86));
        palette.address_bg = hexa(0xFFFFFF, 0.07);
        palette.toolbar_bg = hexa(0xFFFFFF, 0.03);
        palette.card_bg = hexa(0x1B1B22, 0.80);
        palette.bar_bg = hexa(0x18181E, 0.66);
        palette.tile_bg = hexa(0xFFFFFF, 0.05);
        palette.tile_hover = hexa(0xFFFFFF, 0.10);
        palette.border = hexa(0xFFFFFF, 0.14);
        palette.divider = hexa(0xFFFFFF, 0.09);
        palette.text = hexa(0xFFFFFF, 0.96);
        palette.text_secondary = hexa(0xFFFFFF, 0.72);
        palette.text_tertiary = hexa(0xFFFFFF, 0.45);
        palette.accent = hex(0xFF7900);
        palette.accent_text = hex(0xFFFFFF);
        palette.hover = hexa(0xFFFFFF, 0.08);
        palette.pressed = hexa(0xFFFFFF, 0.15);
        palette.selection = hexa(0xFF7900, 0.22);
        palette.selection_border = hexa(0xFF7900, 0.75);
        palette.tab_active = hexa(0xFFFFFF, 0.10);
        palette.danger = hex(0xFF453A);
    } else {
        palette.window_bg = hexa(0xF2F4F8, (0.30 * base_alpha_scale).min(0.82));
        palette.titlebar_bg = hexa(0xFFFFFF, 0.0);
        palette.sidebar_bg = hexa(0xFFFFFF, (0.22 * base_alpha_scale).min(0.62));
        palette.content_bg = hexa(0xFFFFFF, (0.42 * base_alpha_scale).min(0.84));
        palette.address_bg = hexa(0xFFFFFF, 0.45);
        palette.toolbar_bg = hexa(0xFFFFFF, 0.20);
        palette.card_bg = hexa(0xFAFBFD, 0.82);
        palette.bar_bg = hexa(0xF5F7FA, 0.68);
        palette.tile_bg = hexa(0xFFFFFF, 0.36);
        palette.tile_hover = hexa(0xFFFFFF, 0.56);
        palette.border = hexa(0xFFFFFF, 0.48);
        palette.divider = hexa(0x000000, 0.07);
        palette.text = hexa(0x16161A, 0.94);
        palette.text_secondary = hexa(0x16161A, 0.64);
        palette.text_tertiary = hexa(0x16161A, 0.42);
        palette.accent = hex(0xFF7900);
        palette.accent_text = hex(0xFFFFFF);
        palette.hover = hexa(0x000000, 0.05);
        palette.pressed = hexa(0x000000, 0.09);
        palette.selection = hexa(0xFF7900, 0.16);
        palette.selection_border = hexa(0xFF7900, 0.65);
        palette.tab_active = hexa(0xFFFFFF, 0.58);
        palette.danger = hex(0xFF3B30);
    }
    palette.liquid = true;
}

fn apply_black_white_glass_theme(palette: &mut Palette) {
    if palette.dark {
        // Black Glass: deep black translucent surfaces + bright white glass borders & reflections
        palette.window_bg = hexa(0x000000, 0.52);
        palette.titlebar_bg = hexa(0x000000, 0.0);
        palette.sidebar_bg = hexa(0x000000, 0.28);
        palette.content_bg = hexa(0x000000, 0.60);
        palette.address_bg = hexa(0xFFFFFF, 0.06);
        palette.toolbar_bg = hexa(0x000000, 0.20);
        palette.card_bg = hexa(0x080808, 0.88);
        palette.bar_bg = hexa(0x050505, 0.78);
        palette.tile_bg = hexa(0xFFFFFF, 0.04);
        palette.tile_hover = hexa(0xFFFFFF, 0.09);
        palette.border = hexa(0xFFFFFF, 0.22);
        palette.divider = hexa(0xFFFFFF, 0.14);
        palette.text = hex(0xFFFFFF);
        palette.text_secondary = hexa(0xFFFFFF, 0.72);
        palette.text_tertiary = hexa(0xFFFFFF, 0.44);
        palette.accent = hex(0xFFFFFF);
        palette.accent_text = hex(0x000000);
        palette.hover = hexa(0xFFFFFF, 0.09);
        palette.pressed = hexa(0xFFFFFF, 0.16);
        palette.selection = hexa(0xFFFFFF, 0.15);
        palette.selection_border = hexa(0xFFFFFF, 0.82);
        palette.tab_active = hexa(0xFFFFFF, 0.10);
        palette.danger = hex(0xFF6B6B);
    } else {
        // White Glass: highly transparent white glass (NOT solid white!), white outlines & reflections
        palette.window_bg = hexa(0xFFFFFF, 0.20);
        palette.titlebar_bg = hexa(0xFFFFFF, 0.0);
        palette.sidebar_bg = hexa(0xFFFFFF, 0.14);
        palette.content_bg = hexa(0xFFFFFF, 0.28);
        palette.address_bg = hexa(0xFFFFFF, 0.36);
        palette.toolbar_bg = hexa(0xFFFFFF, 0.14);
        palette.card_bg = hexa(0xFFFFFF, 0.56);
        palette.bar_bg = hexa(0xFFFFFF, 0.38);
        palette.tile_bg = hexa(0xFFFFFF, 0.22);
        palette.tile_hover = hexa(0xFFFFFF, 0.40);
        palette.border = hexa(0xFFFFFF, 0.70);
        palette.divider = hexa(0x000000, 0.12);
        palette.text = hex(0x000000);
        palette.text_secondary = hexa(0x000000, 0.68);
        palette.text_tertiary = hexa(0x000000, 0.44);
        palette.accent = hex(0x111111);
        palette.accent_text = hex(0xFFFFFF);
        palette.hover = hexa(0xFFFFFF, 0.28);
        palette.pressed = hexa(0xFFFFFF, 0.44);
        palette.selection = hexa(0xFFFFFF, 0.42);
        palette.selection_border = hexa(0xFFFFFF, 0.90);
        palette.tab_active = hexa(0xFFFFFF, 0.46);
        palette.danger = hex(0xD70015);
    }
    palette.liquid = true;
}

pub fn builtin_theme_display_name(theme: BuiltinTheme) -> &'static str {
    theme.name()
}

pub fn builtin_theme_description(theme: BuiltinTheme) -> &'static str {
    theme.description()
}

pub fn builtin_theme_preview_colors(theme: BuiltinTheme) -> Vec<&'static str> {
    theme.preview_colors()
}

pub fn is_builtin_theme(theme_id: &str) -> bool {
    matches!(theme_id, "macos" | "liquid-glass" | "black-white-glass")
}

pub fn builtin_theme_ids() -> Vec<&'static str> {
    vec!["macos", "liquid-glass", "black-white-glass"]
}
