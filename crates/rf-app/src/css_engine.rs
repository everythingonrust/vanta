//! Genuine CSS Parsing, Validation, Cascade Resolution & GPUI Styling Engine for Vanta
//!
//! Parses custom CSS stylesheets (comments, strings, `:root` custom properties,
//! `var(--name, fallback)` resolution, selector specificity, pseudo-classes
//! `:hover`/`:active`/`:focus`/`:selected`/`:disabled`/`:dark`/`:light`, `@keyframes`
//! declarations, typed color/length/border/shadow/typography/glass properties) and
//! compiles them into an immutable `Arc<ResolvedThemeStyles>` snapshot so per-frame UI
//! rendering performs zero parsing and minimal lookups.
//!
//! Security: CSS is strictly presentation-only. `javascript:`, `expression()`,
//! `@import`, and external/filesystem `url(...)` references are rejected.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use gpui_kit::{
    AbsoluteLength, BoxShadow, Corners, Div, Edges, FontStyle, FontWeight, Hsla, Pixels, Rgba,
    StyleRefinement, Styled, px, rems, rgb, rgba,
};

use crate::theme::Palette;
use crate::theme_custom::{CssValidationError, CssVariables, ValidationSeverity};

/// Maximum `var(--...)` expansion depth to guard against cyclic references.
const MAX_VAR_DEPTH: usize = 16;
/// Maximum accepted CSS payload size (512 KiB).
pub const MAX_CSS_BYTES: usize = 512 * 1024;

/// Validation result with structured line/column diagnostics.
#[derive(Debug, Clone, Default)]
pub struct CssValidationResult {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub diagnostics: Vec<CssValidationError>,
}

/// Pseudo-class qualifiers understood by Vanta's styling engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PseudoState {
    Normal,
    Hover,
    Active,
    Focus,
    Selected,
    Disabled,
}

/// Color-scheme qualifier (`:dark` / `:light` on selectors or `.vanta-dark` / `.vanta-light`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemeQualifier {
    Any,
    Dark,
    Light,
}

/// Specificity `(ids, classes + attrs + pseudos, elements)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Specificity(pub u16, pub u16, pub u16);

/// Parsed CSS rule.
#[derive(Debug, Clone)]
pub struct CssRule {
    pub selector: String,
    pub properties: Vec<(String, String)>,
    pub specificity: Specificity,
    pub order: usize,
}

/// Parsed `@keyframes` block (stored for animation duration/effect matching).
#[derive(Debug, Clone)]
pub struct KeyframeDef {
    pub name: String,
    pub opacity_from: Option<f32>,
    pub opacity_to: Option<f32>,
    pub translate_y_from: Option<f32>,
    pub translate_y_to: Option<f32>,
}

/// Parsed CSS stylesheet.
#[derive(Debug, Clone, Default)]
pub struct Stylesheet {
    pub rules: Vec<CssRule>,
    pub variables: CssVariables,
    pub keyframes: HashMap<String, KeyframeDef>,
    pub warnings: Vec<CssValidationError>,
}

/// Linear gradient parsed into start/end stops + angle (GPUI Fill is solid color; we blend
/// or sample cleanly and expose top/bottom stops for highlight layers).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParsedGradient {
    pub angle_deg: f32,
    pub start: Hsla,
    pub end: Hsla,
}

/// Resolved visual properties for a component selector + state.
#[derive(Debug, Clone, Default)]
pub struct ComputedComponentStyle {
    pub background: Option<Hsla>,
    pub gradient: Option<ParsedGradient>,
    pub text_color: Option<Hsla>,
    pub border_color: Option<Hsla>,
    pub border_widths: Option<Edges<AbsoluteLength>>,
    pub border_dashed: bool,
    pub border_radius: Option<Corners<AbsoluteLength>>,
    pub padding: Option<Edges<AbsoluteLength>>,
    pub margin: Option<Edges<AbsoluteLength>>,
    pub width: Option<Pixels>,
    pub height: Option<Pixels>,
    pub min_width: Option<Pixels>,
    pub min_height: Option<Pixels>,
    pub max_width: Option<Pixels>,
    pub max_height: Option<Pixels>,
    pub gap: Option<Pixels>,
    pub font_family: Option<String>,
    pub font_size: Option<Pixels>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub line_height: Option<f32>,
    pub opacity: Option<f32>,
    pub shadows: Option<Vec<BoxShadow>>,
    pub blur_px: Option<f32>,
    pub transition_ms: Option<u32>,
    pub animation_name: Option<String>,
    pub animation_ms: Option<u32>,
}

impl ComputedComponentStyle {
    pub fn is_empty(&self) -> bool {
        self.background.is_none()
            && self.gradient.is_none()
            && self.text_color.is_none()
            && self.border_color.is_none()
            && self.border_widths.is_none()
            && !self.border_dashed
            && self.border_radius.is_none()
            && self.padding.is_none()
            && self.margin.is_none()
            && self.width.is_none()
            && self.height.is_none()
            && self.min_width.is_none()
            && self.min_height.is_none()
            && self.max_width.is_none()
            && self.max_height.is_none()
            && self.gap.is_none()
            && self.font_family.is_none()
            && self.font_size.is_none()
            && self.font_weight.is_none()
            && self.font_style.is_none()
            && self.line_height.is_none()
            && self.opacity.is_none()
            && self.shadows.is_none()
            && self.blur_px.is_none()
            && self.transition_ms.is_none()
            && self.animation_name.is_none()
    }

    /// Merge another computed style on top (higher specificity / later source order wins).
    pub fn merge_from(&mut self, other: &Self) {
        if other.background.is_some() { self.background = other.background; }
        if other.gradient.is_some() { self.gradient = other.gradient; }
        if other.text_color.is_some() { self.text_color = other.text_color; }
        if other.border_color.is_some() { self.border_color = other.border_color; }
        if other.border_widths.is_some() { self.border_widths = other.border_widths; }
        if other.border_dashed { self.border_dashed = true; }
        if other.border_radius.is_some() { self.border_radius = other.border_radius; }
        if other.padding.is_some() { self.padding = other.padding; }
        if other.margin.is_some() { self.margin = other.margin; }
        if other.width.is_some() { self.width = other.width; }
        if other.height.is_some() { self.height = other.height; }
        if other.min_width.is_some() { self.min_width = other.min_width; }
        if other.min_height.is_some() { self.min_height = other.min_height; }
        if other.max_width.is_some() { self.max_width = other.max_width; }
        if other.max_height.is_some() { self.max_height = other.max_height; }
        if other.gap.is_some() { self.gap = other.gap; }
        if other.font_family.is_some() { self.font_family = other.font_family.clone(); }
        if other.font_size.is_some() { self.font_size = other.font_size; }
        if other.font_weight.is_some() { self.font_weight = other.font_weight; }
        if other.font_style.is_some() { self.font_style = other.font_style; }
        if other.line_height.is_some() { self.line_height = other.line_height; }
        if other.opacity.is_some() { self.opacity = other.opacity; }
        if other.shadows.is_some() { self.shadows = other.shadows.clone(); }
        if other.blur_px.is_some() { self.blur_px = other.blur_px; }
        if other.transition_ms.is_some() { self.transition_ms = other.transition_ms; }
        if other.animation_name.is_some() { self.animation_name = other.animation_name.clone(); }
        if other.animation_ms.is_some() { self.animation_ms = other.animation_ms; }
    }

    /// Apply this computed style onto a `StyleRefinement`.
    pub fn apply_to_refinement(&self, st: &mut StyleRefinement) {
        if let Some(bg) = self.background {
            st.background = Some(bg.into());
        } else if let Some(grad) = self.gradient {
            // GPUI Fill supports solid colors directly; blend endpoints cleanly as base fill.
            let mid = blend_hsla(grad.start, grad.end, 0.5);
            st.background = Some(mid.into());
        }
        if let Some(c) = self.text_color {
            st.text.color = Some(c);
        }
        if let Some(bc) = self.border_color {
            st.border_color = Some(bc);
        }
        if let Some(bw) = self.border_widths {
            st.border_widths = gpui_kit::EdgesRefinement {
                top: Some(bw.top),
                right: Some(bw.right),
                bottom: Some(bw.bottom),
                left: Some(bw.left),
            };
        }
        if self.border_dashed {
            st.border_style = Some(gpui_kit::BorderStyle::Dashed);
        }
        if let Some(r) = self.border_radius {
            st.corner_radii = gpui_kit::CornersRefinement {
                top_left: Some(r.top_left),
                top_right: Some(r.top_right),
                bottom_right: Some(r.bottom_right),
                bottom_left: Some(r.bottom_left),
            };
        }
        if let Some(p) = self.padding {
            st.padding = gpui_kit::EdgesRefinement {
                top: Some(p.top.into()),
                right: Some(p.right.into()),
                bottom: Some(p.bottom.into()),
                left: Some(p.left.into()),
            };
        }
        if let Some(m) = self.margin {
            st.margin = gpui_kit::EdgesRefinement {
                top: Some(m.top.into()),
                right: Some(m.right.into()),
                bottom: Some(m.bottom.into()),
                left: Some(m.left.into()),
            };
        }
        if let Some(w) = self.width {
            st.size.width = Some(w.into());
        }
        if let Some(h) = self.height {
            st.size.height = Some(h.into());
        }
        if let Some(mw) = self.min_width {
            st.min_size.width = Some(mw.into());
        }
        if let Some(mh) = self.min_height {
            st.min_size.height = Some(mh.into());
        }
        if let Some(mw) = self.max_width {
            st.max_size.width = Some(mw.into());
        }
        if let Some(mh) = self.max_height {
            st.max_size.height = Some(mh.into());
        }
        if let Some(g) = self.gap {
            st.gap.width = Some(g.into());
            st.gap.height = Some(g.into());
        }
        if let Some(ref fam) = self.font_family {
            st.text.font_family = Some(fam.clone().into());
        }
        if let Some(sz) = self.font_size {
            st.text.font_size = Some(sz.into());
        }
        if let Some(fw) = self.font_weight {
            st.text.font_weight = Some(fw);
        }
        if let Some(fs) = self.font_style {
            st.text.font_style = Some(fs);
        }
        if let Some(lh) = self.line_height {
            st.text.line_height = Some(gpui_kit::DefiniteLength::Fraction(lh));
        }
        if let Some(op) = self.opacity {
            st.opacity = Some(op.clamp(0.0, 1.0));
        }
        if let Some(ref sh) = self.shadows {
            st.box_shadow = Some(sh.clone());
        }
    }

    /// Apply this computed style onto a GPUI `Div`.
    pub fn apply_to_div(&self, mut el: Div) -> Div {
        self.apply_to_refinement(el.style());
        el
    }
}

/// Complete resolved theme snapshot cached for fast O(1) frame rendering.
#[derive(Debug, Clone, Default)]
pub struct ResolvedThemeStyles {
    pub active: bool,
    pub variables: HashMap<String, String>,
    /// Keyed by `(component_class, scheme_dark, pseudo_state)`.
    components: HashMap<(String, bool, PseudoState), ComputedComponentStyle>,
    pub keyframes: HashMap<String, KeyframeDef>,
    pub global_radius: Option<f32>,
    pub global_radius_sm: Option<f32>,
    pub global_glass_blur: Option<f32>,
    pub global_glass_opacity: Option<f32>,
    pub global_transition_ms: Option<u32>,
    pub global_font_family: Option<String>,
    pub global_font_size: Option<f32>,
    pub global_sidebar_width: Option<f32>,
    pub global_toolbar_height: Option<f32>,
    pub global_row_height: Option<f32>,
    pub liquid_glass: Option<bool>,
}

impl ResolvedThemeStyles {
    /// Resolve a `Stylesheet` into fast typed styles for both light and dark modes.
    pub fn compile(sheet: &Stylesheet) -> Self {
        let mut out = Self {
            active: true,
            variables: sheet.variables.vars.clone(),
            keyframes: sheet.keyframes.clone(),
            ..Default::default()
        };

        out.global_radius = out.var_px("--vanta-radius");
        out.global_radius_sm = out.var_px("--vanta-radius-sm");
        out.global_glass_blur = out.var_px("--vanta-glass-blur");
        out.global_glass_opacity = out
            .var_resolved("--vanta-glass-opacity")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .map(|v| v.clamp(0.0, 1.0));
        out.global_transition_ms = out
            .var_resolved("--vanta-transition")
            .and_then(|v| parse_duration_ms(&v));
        out.global_font_family = out
            .var_resolved("--vanta-font-family")
            .map(|v| clean_font_family(&v))
            .filter(|v| !v.is_empty());
        out.global_font_size = out.var_px("--vanta-font-size");
        out.global_sidebar_width = out.var_px("--vanta-sidebar-width");
        out.global_toolbar_height = out.var_px("--vanta-toolbar-height");
        out.global_row_height = out.var_px("--vanta-row-height");
        out.liquid_glass = out.var_resolved("--vanta-liquid").map(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
        });

        // Sort rules by `(specificity, source_order)` so cascade merges cleanly.
        let mut sorted_rules: Vec<&CssRule> = sheet.rules.iter().collect();
        sorted_rules.sort_by_key(|r| (r.specificity, r.order));

        for rule in sorted_rules {
            for sel_part in split_selector_list(&rule.selector) {
                let Some((class_name, scheme, pseudo)) = parse_component_selector(&sel_part) else {
                    continue;
                };
                let parsed_style = parse_declarations(&rule.properties, &out.variables);
                if parsed_style.is_empty() {
                    continue;
                }
                for is_dark in [false, true] {
                    let matches_scheme = match scheme {
                        SchemeQualifier::Any => true,
                        SchemeQualifier::Dark => is_dark,
                        SchemeQualifier::Light => !is_dark,
                    };
                    if matches_scheme {
                        out.components
                            .entry((class_name.clone(), is_dark, pseudo))
                            .or_default()
                            .merge_from(&parsed_style);
                    }
                }
            }
        }

        out
    }

    pub fn var_resolved(&self, name: &str) -> Option<String> {
        resolve_var_value(
            &format!("var({name})"),
            &self.variables,
            0,
        )
    }

    pub fn var_color(&self, name: &str) -> Option<Hsla> {
        self.var_resolved(name).and_then(|v| parse_css_color(&v))
    }

    pub fn var_px(&self, name: &str) -> Option<f32> {
        self.var_resolved(name).and_then(|v| parse_px(&v))
    }

    /// Lookup merged style for `(component, dark, pseudo)`.
    pub fn style_for(&self, component: &str, dark: bool, pseudo: PseudoState) -> Option<ComputedComponentStyle> {
        if !self.active {
            return None;
        }
        let base = self.components.get(&(component.to_string(), dark, PseudoState::Normal));
        let state = if pseudo != PseudoState::Normal {
            self.components.get(&(component.to_string(), dark, pseudo))
        } else {
            None
        };
        match (base, state) {
            (None, None) => None,
            (Some(b), None) => Some(b.clone()),
            (None, Some(s)) => Some(s.clone()),
            (Some(b), Some(s)) => {
                let mut merged = b.clone();
                merged.merge_from(s);
                Some(merged)
            }
        }
    }

    /// Apply `:root` `--vanta-*` variables and component selectors onto `Palette`.
    pub fn apply_to_palette(&self, p: &mut Palette) {
        if !self.active {
            return;
        }

        // 1. Apply CSS variables (:root)
        let dark = p.dark;
        if let Some(c) = self.var_color("--vanta-window-bg").or_else(|| self.var_color("--vanta-background")).or_else(|| self.var_color("--vanta-bg-primary")) {
            p.window_bg = c;
        }
        if let Some(c) = self.var_color("--vanta-titlebar-bg") { p.titlebar_bg = c; }
        if let Some(c) = self.var_color("--vanta-sidebar-bg").or_else(|| self.var_color("--vanta-surface")) { p.sidebar_bg = c; }
        if let Some(c) = self.var_color("--vanta-content-bg").or_else(|| self.var_color("--vanta-bg-secondary")) { p.content_bg = c; }
        if let Some(c) = self.var_color("--vanta-addressbar-bg") { p.address_bg = c; }
        if let Some(c) = self.var_color("--vanta-toolbar-bg") { p.toolbar_bg = c; }
        if let Some(c) = self.var_color("--vanta-card-bg").or_else(|| self.var_color("--vanta-bg-tertiary")) { p.card_bg = c; }
        if let Some(c) = self.var_color("--vanta-bar-bg") { p.bar_bg = c; }
        if let Some(c) = self.var_color("--vanta-tile-bg") { p.tile_bg = c; }
        if let Some(c) = self.var_color("--vanta-tile-hover") { p.tile_hover = c; }
        if let Some(c) = self.var_color("--vanta-border") { p.border = c; }
        if let Some(c) = self.var_color("--vanta-divider") { p.divider = c; }
        if let Some(c) = self.var_color("--vanta-text").or_else(|| self.var_color("--vanta-text-primary")) { p.text = c; }
        if let Some(c) = self.var_color("--vanta-text-secondary") { p.text_secondary = c; }
        if let Some(c) = self.var_color("--vanta-text-tertiary") { p.text_tertiary = c; }
        if let Some(c) = self.var_color("--vanta-accent") { p.accent = c; }
        if let Some(c) = self.var_color("--vanta-accent-text") { p.accent_text = c; }
        if let Some(c) = self.var_color("--vanta-hover") { p.hover = c; }
        if let Some(c) = self.var_color("--vanta-pressed") { p.pressed = c; }
        if let Some(c) = self.var_color("--vanta-selection") { p.selection = c; }
        if let Some(c) = self.var_color("--vanta-selection-border") { p.selection_border = c; }
        if let Some(c) = self.var_color("--vanta-tab-active") { p.tab_active = c; }
        if let Some(c) = self.var_color("--vanta-danger") { p.danger = c; }

        if let Some(glass_op) = self.global_glass_opacity {
            p.window_bg.a = glass_op.clamp(0.05, 1.0);
        }
        if let Some(liq) = self.liquid_glass {
            p.liquid = liq;
        }

        // 2. Apply component rule overrides onto matching Palette slots
        let apply_bg_text = |comp: &str, bg_slot: &mut Hsla, text_slot: Option<&mut Hsla>| {
            if let Some(st) = self.style_for(comp, dark, PseudoState::Normal) {
                if let Some(bg) = st.background.or_else(|| st.gradient.map(|g| blend_hsla(g.start, g.end, 0.5))) {
                    *bg_slot = bg;
                }
                if let (Some(tc), Some(slot)) = (st.text_color, text_slot) {
                    *slot = tc;
                }
                if let Some(op) = st.opacity {
                    bg_slot.a = (bg_slot.a * op).clamp(0.0, 1.0);
                }
            }
        };

        if let Some(st) = self.style_for("vanta-window", dark, PseudoState::Normal) {
            if let Some(bg) = st.background.or_else(|| st.gradient.map(|g| blend_hsla(g.start, g.end, 0.5))) {
                p.window_bg = bg;
            }
            if let Some(tc) = st.text_color { p.text = tc; }
            if let Some(bc) = st.border_color { p.border = bc; }
        }
        apply_bg_text("vanta-titlebar", &mut p.titlebar_bg, None);
        apply_bg_text("vanta-sidebar", &mut p.sidebar_bg, None);
        apply_bg_text("vanta-file-list", &mut p.content_bg, None);
        apply_bg_text("vanta-content", &mut p.content_bg, None);
        apply_bg_text("vanta-toolbar", &mut p.toolbar_bg, None);
        apply_bg_text("vanta-addressbar", &mut p.address_bg, None);
        apply_bg_text("vanta-card", &mut p.card_bg, None);
        apply_bg_text("vanta-dialog", &mut p.card_bg, None);
        apply_bg_text("vanta-context-menu", &mut p.card_bg, None);
        apply_bg_text("vanta-statusbar", &mut p.bar_bg, None);
        apply_bg_text("vanta-file-card", &mut p.tile_bg, None);

        if let Some(st) = self.style_for("vanta-tab", dark, PseudoState::Selected)
            .or_else(|| self.style_for("vanta-tab-active", dark, PseudoState::Normal))
        {
            if let Some(bg) = st.background { p.tab_active = bg; }
        }
        if let Some(st) = self.style_for("vanta-file-item", dark, PseudoState::Selected) {
            if let Some(bg) = st.background { p.selection = bg; }
            if let Some(bc) = st.border_color { p.selection_border = bc; }
        }
        if let Some(st) = self.style_for("vanta-file-item", dark, PseudoState::Hover) {
            if let Some(bg) = st.background { p.hover = bg; }
        }
        if let Some(st) = self.style_for("vanta-button", dark, PseudoState::Selected)
            .or_else(|| self.style_for("vanta-button-primary", dark, PseudoState::Normal))
        {
            if let Some(bg) = st.background { p.accent = bg; }
            if let Some(tc) = st.text_color { p.accent_text = tc; }
        }
    }
}

/// Centralized CSS Engine managing parsed stylesheet cache and live overrides.
pub struct CssEngine {
    stylesheet_cache: RwLock<Option<Stylesheet>>,
    applied_variables: RwLock<CssVariables>,
    resolved_styles: RwLock<Arc<ResolvedThemeStyles>>,
    preview_styles: RwLock<Option<Arc<ResolvedThemeStyles>>>,
}

impl CssEngine {
    pub fn new() -> Self {
        Self {
            stylesheet_cache: RwLock::new(None),
            applied_variables: RwLock::new(CssVariables::new()),
            resolved_styles: RwLock::new(Arc::new(ResolvedThemeStyles::default())),
            preview_styles: RwLock::new(None),
        }
    }

    /// Validate CSS syntax and security constraints without mutating engine state.
    pub fn validate_static(css: &str) -> CssValidationResult {
        let mut result = CssValidationResult {
            valid: true,
            errors: Vec::new(),
            warnings: Vec::new(),
            diagnostics: Vec::new(),
        };

        let push_err = |res: &mut CssValidationResult, line: usize, column: usize, msg: String| {
            res.valid = false;
            res.errors.push(msg.clone());
            res.diagnostics.push(CssValidationError {
                line,
                column,
                message: msg,
                severity: ValidationSeverity::Error,
            });
        };
        let push_warn = |res: &mut CssValidationResult, line: usize, column: usize, msg: String| {
            res.warnings.push(msg.clone());
            res.diagnostics.push(CssValidationError {
                line,
                column,
                message: msg,
                severity: ValidationSeverity::Warning,
            });
        };

        if css.len() > MAX_CSS_BYTES {
            push_err(&mut result, 1, 1, format!("CSS exceeds maximum allowed size ({MAX_CSS_BYTES} bytes)"));
            return result;
        }
        if css.trim().is_empty() {
            push_err(&mut result, 1, 1, "CSS is empty".to_string());
            return result;
        }

        // Security scan (case-insensitive)
        let lower = css.to_ascii_lowercase();
        for forbidden in ["javascript:", "vbscript:", "expression(", "<script"] {
            if let Some(byte_idx) = lower.find(forbidden) {
                let (l, c) = line_col_at(css, byte_idx);
                push_err(&mut result, l, c, format!("Disallowed unsafe construct '{forbidden}'"));
            }
        }
        if let Some(byte_idx) = lower.find("@import") {
            let (l, c) = line_col_at(css, byte_idx);
            push_err(&mut result, l, c, "@import is blocked for security (no external stylesheets)".to_string());
        }
        if let Some(url_idx) = find_unsafe_url(&lower) {
            let (l, c) = line_col_at(css, url_idx);
            push_err(&mut result, l, c, "External or filesystem url(...) references are blocked for security".to_string());
        }

        // Lexer check: balanced braces, parens, strings, comments
        let mut brace_depth = 0i32;
        let mut paren_depth = 0i32;
        let mut in_comment = false;
        let mut comment_start = (1usize, 1usize);
        let mut in_string: Option<char> = None;
        let mut string_start = (1usize, 1usize);
        let mut line = 1usize;
        let mut col = 1usize;
        let mut chars = css.chars().peekable();

        while let Some(ch) = chars.next() {
            if ch == '\n' {
                line += 1;
                col = 1;
                continue;
            }
            if in_comment {
                if ch == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    col += 2;
                    in_comment = false;
                    continue;
                }
                col += 1;
                continue;
            }
            if let Some(quote) = in_string {
                if ch == '\\' {
                    if chars.next().is_some() {
                        col += 2;
                        continue;
                    }
                } else if ch == quote {
                    in_string = None;
                }
                col += 1;
                continue;
            }
            if ch == '/' && chars.peek() == Some(&'*') {
                in_comment = true;
                comment_start = (line, col);
                chars.next();
                col += 2;
                continue;
            }
            if ch == '"' || ch == '\'' {
                in_string = Some(ch);
                string_start = (line, col);
                col += 1;
                continue;
            }
            match ch {
                '{' => brace_depth += 1,
                '}' => {
                    brace_depth -= 1;
                    if brace_depth < 0 {
                        push_err(&mut result, line, col, "Unmatched closing '}'".to_string());
                        brace_depth = 0;
                    }
                }
                '(' => paren_depth += 1,
                ')' => {
                    paren_depth -= 1;
                    if paren_depth < 0 {
                        push_warn(&mut result, line, col, "Unmatched closing ')'".to_string());
                        paren_depth = 0;
                    }
                }
                _ => {}
            }
            col += 1;
        }

        if in_comment {
            push_err(&mut result, comment_start.0, comment_start.1, "Unclosed '/*' comment".to_string());
        }
        if let Some(q) = in_string {
            push_err(&mut result, string_start.0, string_start.1, format!("Unclosed {q} string literal"));
        }
        if brace_depth > 0 {
            push_err(&mut result, line, col, format!("{brace_depth} unclosed '{{' brace(s)"));
        }
        if paren_depth > 0 {
            push_warn(&mut result, line, col, format!("{paren_depth} unclosed '(' parenthesis"));
        }

        // Parse blocks to catch malformed properties & warn on unsupported CSS properties
        if result.valid {
            if let Ok(sheet) = Self::parse_static(css) {
                for w in sheet.warnings {
                    result.warnings.push(w.message.clone());
                    result.diagnostics.push(w);
                }
            }
        }

        result
    }

    pub fn validate(&self, css: &str) -> CssValidationResult {
        Self::validate_static(css)
    }

    /// Parse CSS into a `Stylesheet` (with line-accurate warnings for unsupported properties).
    pub fn parse_static(css: &str) -> Result<Stylesheet, String> {
        let mut sheet = Stylesheet::default();
        let cleaned = strip_comments_preserving_lines(css);
        let blocks = split_top_level_blocks(&cleaned)?;

        for (order, block) in blocks.into_iter().enumerate() {
            let header = block.header.trim();
            if header.is_empty() {
                continue;
            }
            if header.starts_with("@keyframes") || header.starts_with("@-webkit-keyframes") {
                if let Some(kf) = parse_keyframes(header, &block.body) {
                    sheet.keyframes.insert(kf.name.clone(), kf);
                }
                continue;
            }
            if header.starts_with("@media") {
                // Support `@media (prefers-color-scheme: dark)` / `light` by unwrapping inner blocks
                let scheme_prefix = if header.contains("prefers-color-scheme") && header.contains("dark") {
                    Some(":dark")
                } else if header.contains("prefers-color-scheme") && header.contains("light") {
                    Some(":light")
                } else {
                    None
                };
                if let Some(prefix) = scheme_prefix {
                    if let Ok(inner) = split_top_level_blocks(&block.body) {
                        for (sub_ix, ib) in inner.into_iter().enumerate() {
                            let sel = ib.header.trim();
                            if sel.is_empty() { continue; }
                            let combined = split_selector_list(sel)
                                .into_iter()
                                .map(|s| format!("{s}{prefix}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let props = parse_property_list(&ib.body, ib.start_line, &mut sheet.warnings);
                            if !props.is_empty() {
                                sheet.rules.push(CssRule {
                                    specificity: calculate_specificity(&combined),
                                    selector: combined,
                                    properties: props,
                                    order: order * 100 + sub_ix,
                                });
                            }
                        }
                    }
                } else {
                    sheet.warnings.push(CssValidationError {
                        line: block.start_line,
                        column: 1,
                        message: format!("@media rule '{header}' has limited support (only prefers-color-scheme dark/light is evaluated)"),
                        severity: ValidationSeverity::Warning,
                    });
                }
                continue;
            }
            if header.starts_with('@') {
                sheet.warnings.push(CssValidationError {
                    line: block.start_line,
                    column: 1,
                    message: format!("At-rule '{header}' is not supported"),
                    severity: ValidationSeverity::Warning,
                });
                continue;
            }

            let props = parse_property_list(&block.body, block.start_line, &mut sheet.warnings);
            let is_root = split_selector_list(header).iter().any(|s| s.trim() == ":root" || s.trim() == "*");
            if is_root {
                for (k, v) in &props {
                    if k.starts_with("--") {
                        sheet.variables.insert(k.clone(), v.clone());
                    }
                }
            }
            // Extract custom vars from any rule too so theme-level vars resolve
            for (k, v) in &props {
                if k.starts_with("--") {
                    sheet.variables.vars.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }

            if !props.is_empty() {
                sheet.rules.push(CssRule {
                    specificity: calculate_specificity(header),
                    selector: header.to_string(),
                    properties: props,
                    order,
                });
            }
        }

        Ok(sheet)
    }

    pub fn parse(&self, css: &str) -> Result<Stylesheet, String> {
        let validation = Self::validate_static(css);
        if !validation.valid {
            return Err(validation.errors.join("; "));
        }
        Self::parse_static(css)
    }

    pub fn extract_root_variables(css: &str) -> CssVariables {
        Self::parse_static(css).map(|s| s.variables).unwrap_or_default()
    }

    /// Apply CSS variables (used by built-in themes when no custom CSS overrides them).
    pub fn apply_variables(&self, variables: &CssVariables) {
        *self.applied_variables.write().unwrap() = variables.clone();
        let mut sheet = Stylesheet::default();
        sheet.variables = variables.clone();
        let resolved = Arc::new(ResolvedThemeStyles::compile(&sheet));
        *self.resolved_styles.write().unwrap() = resolved;
    }

    /// Parse and activate a full CSS stylesheet.
    pub fn apply_css(&self, css: &str) -> Result<(), String> {
        let sheet = self.parse(css)?;
        let resolved = Arc::new(ResolvedThemeStyles::compile(&sheet));
        *self.applied_variables.write().unwrap() = sheet.variables.clone();
        *self.stylesheet_cache.write().unwrap() = Some(sheet);
        *self.resolved_styles.write().unwrap() = resolved;
        Ok(())
    }

    /// Clear active custom CSS styles (reverts to neutral inactive state).
    pub fn clear_css(&self) {
        *self.stylesheet_cache.write().unwrap() = None;
        *self.applied_variables.write().unwrap() = CssVariables::new();
        *self.resolved_styles.write().unwrap() = Arc::new(ResolvedThemeStyles::default());
    }

    /// Set a temporary live preview stylesheet without touching the persisted theme.
    pub fn set_preview_css(&self, css: &str) -> Result<(), String> {
        let sheet = self.parse(css)?;
        let resolved = Arc::new(ResolvedThemeStyles::compile(&sheet));
        *self.preview_styles.write().unwrap() = Some(resolved);
        Ok(())
    }

    /// Clear temporary live preview stylesheet.
    pub fn clear_preview(&self) {
        *self.preview_styles.write().unwrap() = None;
    }

    /// Currently effective resolved styles (live preview overrides committed theme).
    pub fn current_resolved(&self) -> Arc<ResolvedThemeStyles> {
        if let Some(prev) = self.preview_styles.read().unwrap().as_ref() {
            return prev.clone();
        }
        self.resolved_styles.read().unwrap().clone()
    }

    pub fn get_custom_property(&self, name: &str) -> Option<String> {
        self.current_resolved().var_resolved(name)
    }

    pub fn get_applied_variables(&self) -> CssVariables {
        self.applied_variables.read().unwrap().clone()
    }

    pub fn get_stylesheet(&self) -> Option<Stylesheet> {
        self.stylesheet_cache.read().unwrap().clone()
    }

    pub fn generate_variables_css(variables: &CssVariables) -> String {
        variables.to_css()
    }

    pub fn merge_css(base: &str, override_css: &str) -> String {
        format!("{base}\n\n/* Custom Theme Override */\n{override_css}")
    }

    /// Format CSS cleanly while preserving strings, comments, `:root`, and `@keyframes`.
    pub fn format_css(css: &str) -> String {
        let mut out = String::with_capacity(css.len() + 64);
        let mut indent = 0usize;
        let mut in_string: Option<char> = None;
        let mut in_comment = false;
        let mut line_buf = String::new();
        let mut chars = css.chars().peekable();

        let flush_line = |out: &mut String, buf: &mut String, indent: usize| {
            let trimmed = buf.trim();
            if !trimmed.is_empty() {
                out.push_str(&"  ".repeat(indent));
                out.push_str(trimmed);
                out.push('\n');
            }
            buf.clear();
        };

        while let Some(ch) = chars.next() {
            if in_comment {
                line_buf.push(ch);
                if ch == '*' && chars.peek() == Some(&'/') {
                    line_buf.push(chars.next().unwrap());
                    in_comment = false;
                    flush_line(&mut out, &mut line_buf, indent);
                }
                continue;
            }
            if let Some(q) = in_string {
                line_buf.push(ch);
                if ch == '\\' {
                    if let Some(esc) = chars.next() {
                        line_buf.push(esc);
                    }
                } else if ch == q {
                    in_string = None;
                }
                continue;
            }
            if ch == '/' && chars.peek() == Some(&'*') {
                flush_line(&mut out, &mut line_buf, indent);
                line_buf.push(ch);
                line_buf.push(chars.next().unwrap());
                in_comment = true;
                continue;
            }
            if ch == '"' || ch == '\'' {
                in_string = Some(ch);
                line_buf.push(ch);
                continue;
            }
            match ch {
                '{' => {
                    let sel = line_buf.trim().to_string();
                    line_buf.clear();
                    if !sel.is_empty() {
                        out.push_str(&"  ".repeat(indent));
                        out.push_str(&sel);
                        out.push_str(" {\n");
                    } else {
                        out.push_str(&"  ".repeat(indent));
                        out.push_str("{\n");
                    }
                    indent += 1;
                }
                '}' => {
                    flush_line(&mut out, &mut line_buf, indent);
                    indent = indent.saturating_sub(1);
                    out.push_str(&"  ".repeat(indent));
                    out.push_str("}\n");
                    if indent == 0 {
                        out.push('\n');
                    }
                }
                ';' => {
                    line_buf.push(';');
                    let normalized = normalize_declaration(&line_buf);
                    line_buf.clear();
                    if !normalized.is_empty() {
                        out.push_str(&"  ".repeat(indent));
                        out.push_str(&normalized);
                        out.push('\n');
                    }
                }
                '\r' | '\n' => {
                    if !line_buf.ends_with(' ') && !line_buf.is_empty() {
                        line_buf.push(' ');
                    }
                }
                c if c.is_whitespace() => {
                    if !line_buf.ends_with(' ') && !line_buf.is_empty() {
                        line_buf.push(' ');
                    }
                }
                _ => line_buf.push(ch),
            }
        }
        flush_line(&mut out, &mut line_buf, indent);
        out.trim().to_string()
    }

    /// Minify CSS while preserving string literals.
    pub fn minify_css(css: &str) -> String {
        let stripped = strip_comments_preserving_lines(css);
        let mut result = String::with_capacity(stripped.len());
        let mut in_string: Option<char> = None;
        let mut prev_ws = false;

        for ch in stripped.chars() {
            if let Some(q) = in_string {
                result.push(ch);
                if ch == q && !result.ends_with(&format!("\\{q}")) {
                    in_string = None;
                }
            } else if ch == '"' || ch == '\'' {
                in_string = Some(ch);
                result.push(ch);
                prev_ws = false;
            } else if ch.is_whitespace() {
                if !prev_ws && !result.is_empty() {
                    let last = result.chars().last().unwrap_or(' ');
                    if !matches!(last, '{' | '}' | ':' | ';' | ',' | '(') {
                        result.push(' ');
                        prev_ws = true;
                    }
                }
            } else {
                if prev_ws && matches!(ch, '{' | '}' | ':' | ';' | ',' | ')') && result.ends_with(' ') {
                    result.pop();
                }
                result.push(ch);
                prev_ws = false;
            }
        }
        result.trim().to_string()
    }
}

impl Default for CssEngine {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Global Engine Singleton & Convenience API
// ============================================================================

static CSS_ENGINE: OnceLock<Arc<CssEngine>> = OnceLock::new();

pub fn css_engine() -> Arc<CssEngine> {
    CSS_ENGINE.get_or_init(|| Arc::new(CssEngine::new())).clone()
}

pub fn init_css_engine() -> Arc<CssEngine> {
    css_engine()
}

pub fn validate_css(css: &str) -> CssValidationResult {
    CssEngine::validate_static(css)
}

pub fn apply_css_variables(variables: &CssVariables) {
    css_engine().apply_variables(variables)
}

pub fn apply_css(css: &str) -> Result<(), String> {
    css_engine().apply_css(css)
}

pub fn clear_css() {
    css_engine().clear_css()
}

pub fn current_styles() -> Arc<ResolvedThemeStyles> {
    css_engine().current_resolved()
}

pub fn format_css(css: &str) -> String {
    CssEngine::format_css(css)
}

pub fn minify_css(css: &str) -> String {
    CssEngine::minify_css(css)
}

// ============================================================================
// Vanta CSS Design System Reference (for autocomplete, editor docs & help)
// ============================================================================

pub const CSS_VARIABLES_REFERENCE: &[(&str, &str)] = &[
    ("--vanta-background", "Primary window background color"),
    ("--vanta-surface", "Sidebar & surface container background"),
    ("--vanta-window-bg", "Main window background (supports rgba translucency)"),
    ("--vanta-titlebar-bg", "Title bar & tab strip background"),
    ("--vanta-sidebar-bg", "Sidebar background"),
    ("--vanta-content-bg", "File list & content pane background"),
    ("--vanta-toolbar-bg", "Toolbar background"),
    ("--vanta-addressbar-bg", "Address & search omnibar background"),
    ("--vanta-card-bg", "Floating cards, menus, dialogs & popovers"),
    ("--vanta-bar-bg", "Status bar & auxiliary bar background"),
    ("--vanta-tile-bg", "Grid tile & Home card background"),
    ("--vanta-tile-hover", "Grid tile hover background"),
    ("--vanta-accent", "Primary accent color"),
    ("--vanta-accent-text", "Text color on accent fills"),
    ("--vanta-text", "Primary text color"),
    ("--vanta-text-secondary", "Secondary / metadata text color"),
    ("--vanta-text-tertiary", "Muted / tertiary text color"),
    ("--vanta-border", "Subtle border & hairline color"),
    ("--vanta-divider", "Divider separator color"),
    ("--vanta-hover", "Interactive item hover fill"),
    ("--vanta-pressed", "Interactive item pressed fill"),
    ("--vanta-selection", "Selected item fill"),
    ("--vanta-selection-border", "Selected item outline"),
    ("--vanta-tab-active", "Active tab fill"),
    ("--vanta-danger", "Destructive action / error color"),
    ("--vanta-radius", "Primary border radius (e.g. 12px)"),
    ("--vanta-radius-sm", "Small control border radius (e.g. 6px)"),
    ("--vanta-glass-blur", "Glass blur radius (e.g. 24px)"),
    ("--vanta-glass-opacity", "Window surface opacity (0.05..1.0)"),
    ("--vanta-transition", "Transition duration (e.g. 200ms)"),
    ("--vanta-font-family", "UI font family override"),
    ("--vanta-font-size", "Base UI font size (e.g. 14px)"),
    ("--vanta-sidebar-width", "Default sidebar width (e.g. 240px)"),
    ("--vanta-toolbar-height", "Toolbar height (e.g. 44px)"),
    ("--vanta-row-height", "File list row height (e.g. 30px)"),
    ("--vanta-liquid", "Enable liquid glass controls (true/false)"),
];

pub const CSS_SELECTORS_REFERENCE: &[(&str, &str)] = &[
    (".vanta-window", "Main explorer window container"),
    (".vanta-titlebar", "Window title bar & tab strip"),
    (".vanta-tab", "Folder tab (supports :hover, :selected, .active)"),
    (".vanta-tab.active", "Active folder tab"),
    (".vanta-toolbar", "Navigation & command toolbar"),
    (".vanta-nav-button", "Back, forward & up navigation buttons"),
    (".vanta-addressbar", "Path breadcrumb & omnibar"),
    (".vanta-searchbar", "Search input container"),
    (".vanta-sidebar", "Left navigation sidebar"),
    (".vanta-sidebar-item", "Sidebar folder/drive entry (:hover, :selected)"),
    (".vanta-file-list", "File list / grid viewport"),
    (".vanta-file-item", "File or folder row (:hover, :selected)"),
    (".vanta-file-card", "Grid / tile item card (:hover, :selected)"),
    (".vanta-preview-panel", "Right/bottom file preview pane"),
    (".vanta-context-menu", "Right-click context menu & dropdown popup"),
    (".vanta-menu-item", "Menu item row (:hover, :disabled)"),
    (".vanta-dialog", "Modal dialog container"),
    (".vanta-button", "Standard action button (:hover, :active)"),
    (".vanta-button.primary", "Primary accent button"),
    (".vanta-input", "Text input & search box (:focus)"),
    (".vanta-statusbar", "Bottom status bar"),
    (".vanta-settings", "Settings view container"),
    (".vanta-settings-card", "Settings option card"),
    (".vanta-home", "Home view container"),
    (".vanta-scrollbar", "Scrollbar thumb/track styling"),
];

pub const SUPPORTED_CSS_PROPERTIES: &[&str] = &[
    "background",
    "background-color",
    "color",
    "border",
    "border-color",
    "border-width",
    "border-style",
    "border-radius",
    "padding",
    "padding-left",
    "padding-right",
    "padding-top",
    "padding-bottom",
    "margin",
    "margin-left",
    "margin-right",
    "margin-top",
    "margin-bottom",
    "width",
    "height",
    "min-width",
    "min-height",
    "max-width",
    "max-height",
    "gap",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "line-height",
    "opacity",
    "box-shadow",
    "backdrop-filter",
    "transition",
    "animation",
];

// ============================================================================
// Internal Lexing, Parsing & Conversion Helpers
// ============================================================================

struct RawBlock {
    header: String,
    body: String,
    start_line: usize,
}

fn line_col_at(text: &str, byte_idx: usize) -> (usize, usize) {
    let prefix = &text[..byte_idx.min(text.len())];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix.rsplit('\n').next().map(|s| s.chars().count() + 1).unwrap_or(1);
    (line, col)
}

fn find_unsafe_url(lower: &str) -> Option<usize> {
    let mut idx = 0;
    while let Some(pos) = lower[idx..].find("url(") {
        let abs = idx + pos;
        let rest = &lower[abs + 4..];
        let arg = rest
            .split(')')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        if !arg.is_empty() && arg != "none" {
            return Some(abs);
        }
        idx = abs + 4;
    }
    None
}

fn strip_comments_preserving_lines(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut in_comment = false;
    let mut in_string: Option<char> = None;
    let mut chars = css.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_comment {
            if ch == '\n' {
                out.push('\n');
            } else if ch == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
            }
            continue;
        }
        if let Some(q) = in_string {
            out.push(ch);
            if ch == '\\' {
                if let Some(esc) = chars.next() {
                    out.push(esc);
                }
            } else if ch == q {
                in_string = None;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_string = Some(ch);
        }
        out.push(ch);
    }
    out
}

fn split_top_level_blocks(css: &str) -> Result<Vec<RawBlock>, String> {
    let mut blocks = Vec::new();
    let mut header = String::new();
    let mut body = String::new();
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut line = 1usize;
    let mut block_start_line = 1usize;
    let mut chars = css.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\n' {
            line += 1;
        }
        if let Some(q) = in_string {
            let target = if depth == 0 { &mut header } else { &mut body };
            target.push(ch);
            if ch == '\\' {
                if let Some(esc) = chars.next() {
                    target.push(esc);
                }
            } else if ch == q {
                in_string = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_string = Some(ch);
            let target = if depth == 0 { &mut header } else { &mut body };
            target.push(ch);
            continue;
        }
        match ch {
            '{' => {
                if depth == 0 {
                    block_start_line = line;
                } else {
                    body.push(ch);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return Err("Unmatched '}'".to_string());
                }
                if depth == 0 {
                    blocks.push(RawBlock {
                        header: std::mem::take(&mut header),
                        body: std::mem::take(&mut body),
                        start_line: block_start_line,
                    });
                } else {
                    body.push(ch);
                }
            }
            _ => {
                if depth == 0 {
                    if header.trim().is_empty() && !ch.is_whitespace() {
                        block_start_line = line;
                    }
                    header.push(ch);
                } else {
                    body.push(ch);
                }
            }
        }
    }
    if depth != 0 {
        return Err("Unbalanced braces".to_string());
    }
    Ok(blocks)
}

fn parse_property_list(
    body: &str,
    start_line: usize,
    warnings: &mut Vec<CssValidationError>,
) -> Vec<(String, String)> {
    let mut props = Vec::new();
    let mut current = String::new();
    let mut paren_depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut line = start_line;
    let mut decl_line = start_line;
    let mut chars = body.chars().peekable();

    let mut push_decl = |raw: &str, dline: usize| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(colon) = trimmed.find(':') {
            let name = trimmed[..colon].trim().to_string();
            let value = trimmed[colon + 1..].trim().to_string();
            if name.is_empty() || value.is_empty() {
                warnings.push(CssValidationError {
                    line: dline,
                    column: 1,
                    message: format!("Incomplete CSS declaration '{trimmed}'"),
                    severity: ValidationSeverity::Warning,
                });
                return;
            }
            if !name.starts_with("--") {
                let lower = name.to_ascii_lowercase();
                if !SUPPORTED_CSS_PROPERTIES.contains(&lower.as_str()) {
                    warnings.push(CssValidationError {
                        line: dline,
                        column: 1,
                        message: format!("Property '{name}' is not supported by Vanta's native renderer"),
                        severity: ValidationSeverity::Warning,
                    });
                }
                props.push((lower, value));
            } else {
                props.push((name, value));
            }
        } else {
            warnings.push(CssValidationError {
                line: dline,
                column: 1,
                message: format!("Missing ':' in CSS declaration '{trimmed}'"),
                severity: ValidationSeverity::Warning,
            });
        }
    };

    while let Some(ch) = chars.next() {
        if ch == '\n' {
            line += 1;
        }
        if let Some(q) = in_string {
            current.push(ch);
            if ch == '\\' {
                if let Some(esc) = chars.next() {
                    current.push(esc);
                }
            } else if ch == q {
                in_string = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_string = Some(ch);
            if current.trim().is_empty() {
                decl_line = line;
            }
            current.push(ch);
            continue;
        }
        match ch {
            '(' => {
                paren_depth += 1;
                current.push(ch);
            }
            ')' => {
                paren_depth = (paren_depth - 1).max(0);
                current.push(ch);
            }
            ';' if paren_depth == 0 => {
                push_decl(&current, decl_line);
                current.clear();
            }
            _ => {
                if current.trim().is_empty() && !ch.is_whitespace() {
                    decl_line = line;
                }
                current.push(ch);
            }
        }
    }
    push_decl(&current, decl_line);
    props
}

fn parse_keyframes(header: &str, body: &str) -> Option<KeyframeDef> {
    let name = header
        .split_whitespace()
        .nth(1)
        .map(|s| s.trim().to_string())?;
    let mut kf = KeyframeDef {
        name,
        opacity_from: None,
        opacity_to: None,
        translate_y_from: None,
        translate_y_to: None,
    };
    let mut dummy = Vec::new();
    if let Ok(frames) = split_top_level_blocks(body) {
        for frame in frames {
            let h = frame.header.trim().to_ascii_lowercase();
            let is_from = h == "from" || h == "0%";
            let is_to = h == "to" || h == "100%";
            for (k, v) in parse_property_list(&frame.body, frame.start_line, &mut dummy) {
                if k == "opacity" {
                    if let Ok(val) = v.trim().parse::<f32>() {
                        if is_from { kf.opacity_from = Some(val); }
                        if is_to { kf.opacity_to = Some(val); }
                    }
                } else if k == "transform" && v.contains("translateY(") {
                    if let Some(inner) = v.split("translateY(").nth(1).and_then(|s| s.split(')').next()) {
                        if let Some(pxv) = parse_px(inner) {
                            if is_from { kf.translate_y_from = Some(pxv); }
                            if is_to { kf.translate_y_to = Some(pxv); }
                        }
                    }
                }
            }
        }
    }
    Some(kf)
}

fn normalize_declaration(raw: &str) -> String {
    let s = raw.trim();
    if let Some(colon) = s.find(':') {
        let prop = s[..colon].trim();
        let val = s[colon + 1..].trim();
        format!("{prop}: {val}")
    } else {
        s.to_string()
    }
}

fn split_selector_list(selector: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    for ch in selector.chars() {
        match ch {
            '(' => { paren += 1; cur.push(ch); }
            ')' => { paren = (paren - 1).max(0); cur.push(ch); }
            '[' => { bracket += 1; cur.push(ch); }
            ']' => { bracket = (bracket - 1).max(0); cur.push(ch); }
            ',' if paren == 0 && bracket == 0 => {
                let t = cur.trim().to_string();
                if !t.is_empty() { out.push(t); }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let t = cur.trim().to_string();
    if !t.is_empty() { out.push(t); }
    out
}

fn calculate_specificity(selector: &str) -> Specificity {
    let mut best = Specificity::default();
    for part in split_selector_list(selector) {
        let ids = part.matches('#').count() as u16;
        let classes = part.matches('.').count() as u16
            + part.matches('[').count() as u16
            + part.matches(':').count() as u16;
        let elems = part
            .split(|c: char| matches!(c, ' ' | '>' | '+' | '~' | '#' | '.' | '[' | ':'))
            .filter(|w| !w.is_empty() && *w != "*")
            .count() as u16;
        let sp = Specificity(ids, classes, elems);
        if sp > best {
            best = sp;
        }
    }
    best
}

fn parse_component_selector(sel: &str) -> Option<(String, SchemeQualifier, PseudoState)> {
    let sel = sel.trim();
    if sel.is_empty() {
        return None;
    }
    let mut scheme = if sel.contains(".vanta-dark") || sel.contains(":dark") {
        SchemeQualifier::Dark
    } else if sel.contains(".vanta-light") || sel.contains(":light") {
        SchemeQualifier::Light
    } else {
        SchemeQualifier::Any
    };

    if sel.contains("prefers-color-scheme: dark") {
        scheme = SchemeQualifier::Dark;
    }

    let pseudo = if sel.contains(":hover") {
        PseudoState::Hover
    } else if sel.contains(":active") {
        PseudoState::Active
    } else if sel.contains(":focus") {
        PseudoState::Focus
    } else if sel.contains(":selected") || sel.contains(".selected") || sel.contains(".active") {
        PseudoState::Selected
    } else if sel.contains(":disabled") || sel.contains(".disabled") {
        PseudoState::Disabled
    } else {
        PseudoState::Normal
    };

    // Map `:root`, `body`, `*` to `vanta-window` if no explicit `.vanta-*` class is present
    let mut class_name: Option<String> = None;
    for token in sel.split(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')) {
        if let Some(pos) = token.find(".vanta-") {
            let sub = &token[pos + 1..];
            let end = sub
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                .unwrap_or(sub.len());
            let name = &sub[..end];
            if !matches!(name, "vanta-dark" | "vanta-light") {
                class_name = Some(name.to_string());
            }
        }
    }
    let comp = class_name.or_else(|| {
        if sel == "body" || sel == ":root" || sel == "*" {
            Some("vanta-window".to_string())
        } else {
            None
        }
    })?;

    // Handle `.vanta-tab.active` / `.vanta-button.primary` compound convenience selectors
    let comp = if comp == "vanta-button" && sel.contains(".primary") {
        "vanta-button-primary".to_string()
    } else if comp == "vanta-tab" && sel.contains(".active") {
        return Some(("vanta-tab".to_string(), scheme, PseudoState::Selected));
    } else {
        comp
    };

    Some((comp, scheme, pseudo))
}

fn resolve_var_value(raw: &str, vars: &HashMap<String, String>, depth: usize) -> Option<String> {
    if depth >= MAX_VAR_DEPTH {
        return None;
    }
    let mut current = raw.trim().to_string();
    for _ in 0..MAX_VAR_DEPTH {
        let Some(var_start) = current.find("var(") else {
            return Some(current);
        };
        let rest = &current[var_start + 4..];
        let mut paren = 1i32;
        let mut end_rel = None;
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => paren += 1,
                ')' => {
                    paren -= 1;
                    if paren == 0 {
                        end_rel = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let end_rel = end_rel?;
        let inner = &rest[..end_rel];
        let (var_name, fallback) = if let Some(comma) = split_top_level_comma_once(inner) {
            (comma.0.trim(), Some(comma.1.trim()))
        } else {
            (inner.trim(), None)
        };
        let replacement = if let Some(val) = vars.get(var_name) {
            resolve_var_value(val, vars, depth + 1)?
        } else if let Some(fb) = fallback {
            resolve_var_value(fb, vars, depth + 1)?
        } else {
            return None;
        };
        let mut next = String::with_capacity(current.len() + replacement.len());
        next.push_str(&current[..var_start]);
        next.push_str(&replacement);
        next.push_str(&rest[end_rel + 1..]);
        current = next;
    }
    Some(current)
}

fn split_top_level_comma_once(s: &str) -> Option<(&str, &str)> {
    let mut paren = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => paren += 1,
            ')' => paren = (paren - 1).max(0),
            ',' if paren == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

fn parse_declarations(props: &[(String, String)], vars: &HashMap<String, String>) -> ComputedComponentStyle {
    let mut st = ComputedComponentStyle::default();
    for (name, raw_val) in props {
        if name.starts_with("--") {
            continue;
        }
        let val = resolve_var_value(raw_val, vars, 0).unwrap_or_else(|| raw_val.clone());
        let val = val.trim().trim_end_matches("!important").trim();
        match name.as_str() {
            "background" | "background-color" => {
                if let Some(grad) = parse_linear_gradient(val) {
                    st.gradient = Some(grad);
                } else if let Some(c) = parse_css_color(val) {
                    st.background = Some(c);
                }
            }
            "color" => {
                if let Some(c) = parse_css_color(val) {
                    st.text_color = Some(c);
                }
            }
            "border-color" => {
                if let Some(c) = parse_css_color(val) {
                    st.border_color = Some(c);
                }
            }
            "border-width" => {
                if let Some(edges) = parse_edges_lengths(val) {
                    st.border_widths = Some(edges);
                }
            }
            "border-style" => {
                if val.eq_ignore_ascii_case("dashed") {
                    st.border_dashed = true;
                } else if val.eq_ignore_ascii_case("none") {
                    st.border_widths = Some(Edges::all(px(0.).into()));
                }
            }
            "border" => {
                parse_border_shorthand(val, &mut st);
            }
            "border-radius" => {
                if let Some(corners) = parse_corners_lengths(val) {
                    st.border_radius = Some(corners);
                }
            }
            "padding" => {
                if let Some(e) = parse_edges_lengths(val) {
                    st.padding = Some(e);
                }
            }
            "padding-left" => set_edge(&mut st.padding, val, 3),
            "padding-right" => set_edge(&mut st.padding, val, 1),
            "padding-top" => set_edge(&mut st.padding, val, 0),
            "padding-bottom" => set_edge(&mut st.padding, val, 2),
            "margin" => {
                if let Some(e) = parse_edges_lengths(val) {
                    st.margin = Some(e);
                }
            }
            "margin-left" => set_edge(&mut st.margin, val, 3),
            "margin-right" => set_edge(&mut st.margin, val, 1),
            "margin-top" => set_edge(&mut st.margin, val, 0),
            "margin-bottom" => set_edge(&mut st.margin, val, 2),
            "width" => st.width = parse_px(val).map(px),
            "height" => st.height = parse_px(val).map(px),
            "min-width" => st.min_width = parse_px(val).map(px),
            "min-height" => st.min_height = parse_px(val).map(px),
            "max-width" => st.max_width = parse_px(val).map(px),
            "max-height" => st.max_height = parse_px(val).map(px),
            "gap" => st.gap = parse_px(val).map(px),
            "font-family" => {
                let fam = clean_font_family(val);
                if !fam.is_empty() { st.font_family = Some(fam); }
            }
            "font-size" => st.font_size = parse_px(val).map(px),
            "font-weight" => st.font_weight = parse_font_weight(val),
            "font-style" => {
                st.font_style = match val.to_ascii_lowercase().as_str() {
                    "italic" => Some(FontStyle::Italic),
                    "oblique" => Some(FontStyle::Oblique),
                    "normal" => Some(FontStyle::Normal),
                    _ => None,
                };
            }
            "line-height" => {
                if let Ok(f) = val.parse::<f32>() {
                    st.line_height = Some(f.clamp(0.8, 3.0));
                }
            }
            "opacity" => {
                if let Ok(f) = val.parse::<f32>() {
                    st.opacity = Some(f.clamp(0.0, 1.0));
                }
            }
            "box-shadow" => {
                if let Some(sh) = parse_box_shadows(val) {
                    st.shadows = Some(sh);
                }
            }
            "backdrop-filter" => {
                if let Some(blur) = val.split("blur(").nth(1).and_then(|s| s.split(')').next()).and_then(parse_px) {
                    st.blur_px = Some(blur.clamp(0.0, 100.0));
                }
            }
            "transition" => {
                st.transition_ms = parse_duration_ms(val);
            }
            "animation" => {
                let mut parts = val.split_whitespace();
                if let Some(first) = parts.next() {
                    if let Some(ms) = parse_duration_ms(first) {
                        st.animation_ms = Some(ms);
                    } else {
                        st.animation_name = Some(first.to_string());
                    }
                }
                for p in parts {
                    if st.animation_ms.is_none() {
                        if let Some(ms) = parse_duration_ms(p) {
                            st.animation_ms = Some(ms);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    st
}

fn set_edge(slot: &mut Option<Edges<AbsoluteLength>>, val: &str, idx: usize) {
    let Some(v) = parse_abs_len(val) else { return };
    let mut e = slot.unwrap_or_else(|| Edges::all(px(0.).into()));
    match idx {
        0 => e.top = v,
        1 => e.right = v,
        2 => e.bottom = v,
        _ => e.left = v,
    }
    *slot = Some(e);
}

fn clean_font_family(val: &str) -> String {
    val.split(',')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string()
}

pub fn parse_css_color(raw: &str) -> Option<Hsla> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("transparent") {
        return Some(gpui_kit::transparent_black());
    }
    if let Some(hex_str) = s.strip_prefix('#') {
        return parse_hex_color(hex_str);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parse_channel(parts[0])?;
            let g = parse_channel(parts[1])?;
            let b = parse_channel(parts[2])?;
            let a = parse_alpha(parts[3])?;
            return Some(Rgba { r, g, b, a }.into());
        }
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parse_channel(parts[0])?;
            let g = parse_channel(parts[1])?;
            let b = parse_channel(parts[2])?;
            return Some(Rgba { r, g, b, a: 1.0 }.into());
        }
    }
    if let Some(inner) = lower.strip_prefix("hsla(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let h = (parts[0].trim().trim_end_matches("deg").parse::<f32>().ok()? % 360.0) / 360.0;
            let sat = parts[1].trim().trim_end_matches('%').parse::<f32>().ok()? / 100.0;
            let l = parts[2].trim().trim_end_matches('%').parse::<f32>().ok()? / 100.0;
            let a = parse_alpha(parts[3])?;
            return Some(gpui_kit::hsla(h.clamp(0.0, 1.0), sat.clamp(0.0, 1.0), l.clamp(0.0, 1.0), a));
        }
    }
    if let Some(inner) = lower.strip_prefix("hsl(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let h = (parts[0].trim().trim_end_matches("deg").parse::<f32>().ok()? % 360.0) / 360.0;
            let sat = parts[1].trim().trim_end_matches('%').parse::<f32>().ok()? / 100.0;
            let l = parts[2].trim().trim_end_matches('%').parse::<f32>().ok()? / 100.0;
            return Some(gpui_kit::hsla(h.clamp(0.0, 1.0), sat.clamp(0.0, 1.0), l.clamp(0.0, 1.0), 1.0));
        }
    }
    match lower.as_str() {
        "black" => Some(rgb(0x000000).into()),
        "white" => Some(rgb(0xFFFFFF).into()),
        "red" => Some(rgb(0xFF0000).into()),
        "green" => Some(rgb(0x008000).into()),
        "blue" => Some(rgb(0x0000FF).into()),
        "orange" => Some(rgb(0xFFA500).into()),
        "yellow" => Some(rgb(0xFFFF00).into()),
        "cyan" => Some(rgb(0x00FFFF).into()),
        "magenta" => Some(rgb(0xFF00FF).into()),
        "gray" | "grey" => Some(rgb(0x808080).into()),
        _ => None,
    }
}

fn parse_hex_color(h: &str) -> Option<Hsla> {
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        3 => {
            let r = ((v >> 8) & 0xF) * 17;
            let g = ((v >> 4) & 0xF) * 17;
            let b = (v & 0xF) * 17;
            Some(rgb((r << 16) | (g << 8) | b).into())
        }
        4 => {
            let r = ((v >> 12) & 0xF) * 17;
            let g = ((v >> 8) & 0xF) * 17;
            let b = ((v >> 4) & 0xF) * 17;
            let a = (v & 0xF) * 17;
            Some(rgba((r << 24) | (g << 16) | (b << 8) | a).into())
        }
        6 => Some(rgb(v).into()),
        8 => Some(rgba(v).into()),
        _ => None,
    }
}

fn parse_channel(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(pct) = s.strip_suffix('%') {
        Some((pct.trim().parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0))
    } else {
        Some((s.parse::<f32>().ok()? / 255.0).clamp(0.0, 1.0))
    }
}

fn parse_alpha(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(pct) = s.strip_suffix('%') {
        Some((pct.trim().parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0))
    } else {
        Some(s.parse::<f32>().ok()?.clamp(0.0, 1.0))
    }
}

fn parse_linear_gradient(val: &str) -> Option<ParsedGradient> {
    let lower = val.trim();
    if !lower.to_ascii_lowercase().starts_with("linear-gradient(") || !lower.ends_with(')') {
        return None;
    }
    let inner = &lower["linear-gradient(".len()..lower.len() - 1];
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    for ch in inner.chars() {
        match ch {
            '(' => { paren += 1; cur.push(ch); }
            ')' => { paren = (paren - 1).max(0); cur.push(ch); }
            ',' if paren == 0 => {
                parts.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    if parts.len() < 2 {
        return None;
    }
    let mut angle = 180.0f32;
    let mut idx = 0usize;
    if parts[0].ends_with("deg") {
        if let Ok(a) = parts[0].trim_end_matches("deg").trim().parse::<f32>() {
            angle = a;
            idx = 1;
        }
    } else if parts[0].starts_with("to ") {
        angle = match parts[0].to_ascii_lowercase().as_str() {
            "to top" => 0.0,
            "to right" => 90.0,
            "to bottom" => 180.0,
            "to left" => 270.0,
            _ => 180.0,
        };
        idx = 1;
    }
    let stops: Vec<Hsla> = parts[idx..]
        .iter()
        .filter_map(|p| {
            // strip trailing percentage e.g. `rgba(255,255,255,0.1) 50%`
            let color_part = if let Some(paren_end) = p.rfind(')') {
                &p[..=paren_end]
            } else {
                p.split_whitespace().next().unwrap_or(p)
            };
            parse_css_color(color_part)
        })
        .collect();
    if stops.is_empty() {
        return None;
    }
    let start = stops[0];
    let end = *stops.last().unwrap_or(&start);
    Some(ParsedGradient { angle_deg: angle, start, end })
}

fn blend_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let ra: Rgba = a.into();
    let rb: Rgba = b.into();
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: ra.r * (1.0 - t) + rb.r * t,
        g: ra.g * (1.0 - t) + rb.g * t,
        b: ra.b * (1.0 - t) + rb.b * t,
        a: ra.a * (1.0 - t) + rb.a * t,
    }
    .into()
}

pub fn parse_px(val: &str) -> Option<f32> {
    let s = val.trim();
    if s == "0" {
        return Some(0.0);
    }
    if let Some(n) = s.strip_suffix("px") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    }
    if let Some(n) = s.strip_suffix("rem") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|r| r * 14.0);
    }
    if let Some(n) = s.strip_suffix("pt") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|p| p * 1.333_333_4);
    }
    s.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_abs_len(val: &str) -> Option<AbsoluteLength> {
    let s = val.trim();
    if let Some(n) = s.strip_suffix("rem") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|r| rems(r).into());
    }
    parse_px(s).map(|v| px(v).into())
}

fn parse_edges_lengths(val: &str) -> Option<Edges<AbsoluteLength>> {
    let parts: Vec<AbsoluteLength> = val.split_whitespace().filter_map(parse_abs_len).collect();
    match parts.as_slice() {
        [a] => Some(Edges::all(*a)),
        [v, h] => Some(Edges { top: *v, right: *h, bottom: *v, left: *h }),
        [t, h, b] => Some(Edges { top: *t, right: *h, bottom: *b, left: *h }),
        [t, r, b, l, ..] => Some(Edges { top: *t, right: *r, bottom: *b, left: *l }),
        _ => None,
    }
}

fn parse_corners_lengths(val: &str) -> Option<Corners<AbsoluteLength>> {
    let parts: Vec<AbsoluteLength> = val.split_whitespace().filter_map(parse_abs_len).collect();
    match parts.as_slice() {
        [a] => Some(Corners {
            top_left: *a,
            top_right: *a,
            bottom_right: *a,
            bottom_left: *a,
        }),
        [tl_br, tr_bl] => Some(Corners {
            top_left: *tl_br,
            top_right: *tr_bl,
            bottom_right: *tl_br,
            bottom_left: *tr_bl,
        }),
        [tl, tr_bl, br] => Some(Corners {
            top_left: *tl,
            top_right: *tr_bl,
            bottom_right: *br,
            bottom_left: *tr_bl,
        }),
        [tl, tr, br, bl, ..] => Some(Corners {
            top_left: *tl,
            top_right: *tr,
            bottom_right: *br,
            bottom_left: *bl,
        }),
        _ => None,
    }
}

fn parse_border_shorthand(val: &str, st: &mut ComputedComponentStyle) {
    if val.eq_ignore_ascii_case("none") {
        st.border_widths = Some(Edges::all(px(0.).into()));
        return;
    }
    // Split keeping `rgba(...)` intact
    let tokens = split_space_keeping_parens(val);
    for tok in tokens {
        if tok.eq_ignore_ascii_case("dashed") {
            st.border_dashed = true;
        } else if let Some(c) = parse_css_color(&tok) {
            st.border_color = Some(c);
        } else if let Some(w) = parse_abs_len(&tok) {
            st.border_widths = Some(Edges::all(w));
        }
    }
}

fn split_space_keeping_parens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    for ch in s.chars() {
        match ch {
            '(' => { paren += 1; cur.push(ch); }
            ')' => { paren = (paren - 1).max(0); cur.push(ch); }
            c if c.is_whitespace() && paren == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_font_weight(val: &str) -> Option<FontWeight> {
    match val.trim().to_ascii_lowercase().as_str() {
        "100" | "thin" => Some(FontWeight::THIN),
        "200" | "extralight" => Some(FontWeight::EXTRA_LIGHT),
        "300" | "light" => Some(FontWeight::LIGHT),
        "400" | "normal" => Some(FontWeight::NORMAL),
        "500" | "medium" => Some(FontWeight::MEDIUM),
        "600" | "semibold" => Some(FontWeight::SEMIBOLD),
        "700" | "bold" => Some(FontWeight::BOLD),
        "800" | "extrabold" => Some(FontWeight::EXTRA_BOLD),
        "900" | "black" => Some(FontWeight::BLACK),
        _ => None,
    }
}

fn parse_duration_ms(val: &str) -> Option<u32> {
    for tok in val.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if let Some(ms) = lower.strip_suffix("ms") {
            if let Ok(v) = ms.trim().parse::<f32>() {
                return Some((v.clamp(0.0, 5000.0)).round() as u32);
            }
        } else if let Some(s) = lower.strip_suffix('s') {
            if let Ok(v) = s.trim().parse::<f32>() {
                return Some(((v * 1000.0).clamp(0.0, 5000.0)).round() as u32);
            }
        }
    }
    None
}

fn parse_box_shadows(val: &str) -> Option<Vec<BoxShadow>> {
    if val.eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    let mut shadows = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    let mut segments = Vec::new();
    for ch in val.chars() {
        match ch {
            '(' => { paren += 1; cur.push(ch); }
            ')' => { paren = (paren - 1).max(0); cur.push(ch); }
            ',' if paren == 0 => {
                segments.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        segments.push(cur);
    }

    for seg in segments {
        let tokens = split_space_keeping_parens(seg.trim());
        let mut nums = Vec::new();
        let mut color = None;
        for tok in tokens {
            if tok.eq_ignore_ascii_case("inset") {
                continue;
            }
            if let Some(c) = parse_css_color(&tok) {
                color = Some(c);
            } else if let Some(n) = parse_px(&tok) {
                nums.push(n);
            }
        }
        if nums.len() >= 2 {
            let x = nums[0];
            let y = nums[1];
            let blur = nums.get(2).copied().unwrap_or(0.0).max(0.0);
            let spread = nums.get(3).copied().unwrap_or(0.0);
            let col = color.unwrap_or_else(|| rgba(0x00000040).into());
            shadows.push(
                BoxShadow::new(px(x), px(y), col)
                    .blur_radius(px(blur))
                    .spread_radius(px(spread)),
            );
        }
    }

    if shadows.is_empty() { None } else { Some(shadows) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variables_and_resolves_var_fallbacks() {
        let css = r#"
            :root {
                --vanta-accent: #FF7900;
                --vanta-surface: rgba(20, 20, 20, 0.75);
                --vanta-radius: 14px;
            }
            .vanta-sidebar {
                background: var(--vanta-surface);
                border-radius: var(--vanta-radius);
                color: var(--missing, #FFFFFF);
            }
        "#;
        let sheet = CssEngine::parse_static(css).unwrap();
        let resolved = ResolvedThemeStyles::compile(&sheet);
        let sidebar = resolved.style_for("vanta-sidebar", true, PseudoState::Normal).unwrap();
        assert!(sidebar.background.is_some());
        assert!(sidebar.text_color.is_some());
        assert_eq!(resolved.global_radius, Some(14.0));
    }

    #[test]
    fn blocks_unsafe_css_constructs() {
        let res = CssEngine::validate_static(".vanta-window { background: url(https://evil.test/x.png); }");
        assert!(!res.valid);
        let res2 = CssEngine::validate_static("@import 'other.css'; .vanta-window { color: red; }");
        assert!(!res2.valid);
        let res3 = CssEngine::validate_static(".vanta-window { width: expression(alert(1)); }");
        assert!(!res3.valid);
    }

    #[test]
    fn supports_pseudo_classes_and_specificity_cascade() {
        let css = r#"
            .vanta-file-item { border-radius: 8px; opacity: 0.9; }
            .vanta-file-item:hover { background: rgba(255, 121, 0, 0.15); }
            .vanta-file-item:selected { background: rgba(255, 121, 0, 0.30); border: 1px solid #FF7900; }
        "#;
        let sheet = CssEngine::parse_static(css).unwrap();
        let resolved = ResolvedThemeStyles::compile(&sheet);
        let hover = resolved.style_for("vanta-file-item", true, PseudoState::Hover).unwrap();
        let sel = resolved.style_for("vanta-file-item", true, PseudoState::Selected).unwrap();
        assert_eq!(hover.opacity, Some(0.9));
        assert!(hover.background.is_some());
        assert!(sel.border_color.is_some());
    }

    #[test]
    fn formats_css_preserving_strings_and_comments() {
        let messy = "/* header */ :root{--a:#112233;--b:\"a;b\";}.vanta-window{background:var(--a);padding:8px 12px;}";
        let formatted = CssEngine::format_css(messy);
        assert!(formatted.contains("/* header */"));
        assert!(formatted.contains("--b: \"a;b\";"));
        assert!(CssEngine::validate_static(&formatted).valid);
    }
}
