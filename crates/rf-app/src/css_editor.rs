//! Integrated CSS Theme Editor for Vanta Custom Themes
//!
//! Provides syntax highlighting, line numbers, live CSS validation with diagnostics,
//! CSS formatting, zoom controls, search highlight, toggleable Vanta CSS variable &
//! selector reference drawer, quick snippet insertion, clipboard import/export,
//! live mini-window preview driven by `CssEngine`, and full Save / Apply / Reset /
//! Cancel Preview workflows.

use std::cell::RefCell;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::css_engine::{CssEngine, CssValidationResult, ResolvedThemeStyles};
use crate::settings_view::{button as settings_button, button_primary as settings_button_primary};
use crate::t;
use crate::theme::{self, Palette, hex};
use crate::theme_custom::{CustomTheme, CustomThemeMetadata, ValidationSeverity};
use crate::theme_manager::{self, ThemeSource};

/// Default starter CSS shown when creating a new custom theme.
pub const STARTER_CSS: &str = r#":root {
  --vanta-background: #0c0d10;
  --vanta-surface: rgba(24, 26, 32, 0.82);
  --vanta-accent: #ff7900;
  --vanta-text: #f5f7fa;
  --vanta-text-secondary: #a2aab8;
  --vanta-border: rgba(255, 255, 255, 0.12);
  --vanta-glass-blur: 24px;
  --vanta-radius: 12px;
  --vanta-transition: 200ms;
}

.vanta-window {
  background: var(--vanta-background);
}

.vanta-sidebar {
  background: var(--vanta-surface);
  border-radius: var(--vanta-radius);
}

.vanta-button:hover {
  background: rgba(255, 121, 0, 0.18);
  transition: var(--vanta-transition);
}

.vanta-file-item {
  border-radius: var(--vanta-radius);
}
"#;

/// CSS Editor mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssEditorMode {
    Create,
    Edit,
    Preview,
}

/// Persistent editor session state so edits survive GPUI re-renders inside Settings.
#[derive(Debug, Clone)]
pub struct EditorSession {
    pub key: Option<String>,
    pub theme_id: Option<String>,
    pub mode: CssEditorMode,
    pub name: String,
    pub description: String,
    pub content: String,
    pub original_css: String,
    pub is_dirty: bool,
    pub preview_enabled: bool,
    pub zoom_px: f32,
    pub show_reference: bool,
    pub split_ratio: f32,
    pub validation: CssValidationResult,
    pub status: Option<(String, bool)>,
}

impl EditorSession {
    pub fn new_create() -> Self {
        let validation = CssEngine::validate_static(STARTER_CSS);
        Self {
            key: Some(String::new()),
            theme_id: None,
            mode: CssEditorMode::Create,
            name: "New Custom Theme".to_string(),
            description: "Custom CSS theme for Vanta".to_string(),
            content: STARTER_CSS.to_string(),
            original_css: STARTER_CSS.to_string(),
            is_dirty: false,
            preview_enabled: true,
            zoom_px: 12.0,
            show_reference: false,
            split_ratio: 0.62,
            validation,
            status: None,
        }
    }

    pub fn new_edit(theme: &CustomTheme) -> Self {
        let validation = CssEngine::validate_static(&theme.css);
        Self {
            key: Some(theme.metadata.id.clone()),
            theme_id: Some(theme.metadata.id.clone()),
            mode: CssEditorMode::Edit,
            name: theme.metadata.name.clone(),
            description: theme.metadata.description.clone(),
            content: theme.css.clone(),
            original_css: theme.css.clone(),
            is_dirty: false,
            preview_enabled: true,
            zoom_px: 12.0,
            show_reference: false,
            split_ratio: 0.62,
            validation,
            status: None,
        }
    }

    pub fn new_preview(theme: &CustomTheme) -> Self {
        let mut s = Self::new_edit(theme);
        s.mode = CssEditorMode::Preview;
        s
    }

    pub fn revalidate(&mut self) {
        self.validation = CssEngine::validate_static(&self.content);
        if self.preview_enabled && self.validation.valid {
            let _ = theme_manager::preview_live_css(&self.content);
        }
    }
}

thread_local! {
    static ACTIVE_SESSION: RefCell<Option<EditorSession>> = const { RefCell::new(None) };
}

fn with_session<R>(f: impl FnOnce(&mut EditorSession) -> R) -> Option<R> {
    ACTIVE_SESSION.with(|cell| cell.borrow_mut().as_mut().map(f))
}

fn clear_session() {
    ACTIVE_SESSION.with(|cell| *cell.borrow_mut() = None);
}

/// Token kinds for lightweight CSS syntax highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssTokenKind {
    Plain,
    Comment,
    Selector,
    Property,
    Variable,
    HexColor,
    Number,
    Punctuation,
}

/// Tokenize a single CSS line for syntax-colored rendering.
pub fn tokenize_css_line(line: &str) -> Vec<(CssTokenKind, String)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("/*") || trimmed.starts_with('*') || trimmed.starts_with("*/") {
        return vec![(CssTokenKind::Comment, line.to_string())];
    }

    if let Some(colon) = line.find(':') {
        let before = &line[..colon];
        let after = &line[colon + 1..];
        let prop_trimmed = before.trim();
        let looks_like_decl = !prop_trimmed.is_empty()
            && !before.contains('{')
            && !prop_trimmed.starts_with('.')
            && !prop_trimmed.starts_with('#')
            && !prop_trimmed.starts_with(':')
            && !prop_trimmed.starts_with('@')
            && prop_trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if looks_like_decl {
            let mut out = Vec::new();
            let prop_kind = if prop_trimmed.starts_with("--") {
                CssTokenKind::Variable
            } else {
                CssTokenKind::Property
            };
            out.push((prop_kind, before.to_string()));
            out.push((CssTokenKind::Punctuation, ":".to_string()));
            tokenize_value_segment(after, &mut out);
            return out;
        }
    }

    if trimmed.starts_with('.')
        || trimmed.starts_with('#')
        || trimmed.starts_with(':')
        || trimmed.starts_with('@')
        || line.contains('{')
    {
        return vec![(CssTokenKind::Selector, line.to_string())];
    }

    if trimmed == "}" || trimmed == "};" {
        return vec![(CssTokenKind::Punctuation, line.to_string())];
    }

    vec![(CssTokenKind::Plain, line.to_string())]
}

fn tokenize_value_segment(segment: &str, out: &mut Vec<(CssTokenKind, String)>) {
    let mut cur = String::new();
    let chars: Vec<char> = segment.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '#' {
            if !cur.is_empty() {
                out.push((CssTokenKind::Plain, std::mem::take(&mut cur)));
            }
            let mut tok = String::from('#');
            i += 1;
            while i < chars.len() && chars[i].is_ascii_hexdigit() {
                tok.push(chars[i]);
                i += 1;
            }
            out.push((CssTokenKind::HexColor, tok));
            continue;
        }
        if ch == '-' && i + 1 < chars.len() && chars[i + 1] == '-' {
            if !cur.is_empty() {
                out.push((CssTokenKind::Plain, std::mem::take(&mut cur)));
            }
            let mut tok = String::from("--");
            i += 2;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '-') {
                tok.push(chars[i]);
                i += 1;
            }
            out.push((CssTokenKind::Variable, tok));
            continue;
        }
        if ch.is_ascii_digit() {
            if !cur.is_empty() {
                out.push((CssTokenKind::Plain, std::mem::take(&mut cur)));
            }
            let mut tok = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '%') {
                tok.push(chars[i]);
                i += 1;
            }
            out.push((CssTokenKind::Number, tok));
            continue;
        }
        if ch == ';' || ch == '(' || ch == ')' || ch == ',' {
            if !cur.is_empty() {
                out.push((CssTokenKind::Plain, std::mem::take(&mut cur)));
            }
            out.push((CssTokenKind::Punctuation, ch.to_string()));
            i += 1;
            continue;
        }
        cur.push(ch);
        i += 1;
    }
    if !cur.is_empty() {
        out.push((CssTokenKind::Plain, cur));
    }
}

fn token_color(kind: CssTokenKind, p: &Palette) -> Hsla {
    if p.dark {
        match kind {
            CssTokenKind::Plain => p.text,
            CssTokenKind::Comment => hex(0x6C7A89),
            CssTokenKind::Selector => hex(0x7CC4FA),
            CssTokenKind::Property => hex(0x9CDCFE),
            CssTokenKind::Variable => hex(0xD7BA7D),
            CssTokenKind::HexColor => hex(0xCE9178),
            CssTokenKind::Number => hex(0xB5CEA8),
            CssTokenKind::Punctuation => p.text_secondary,
        }
    } else {
        match kind {
            CssTokenKind::Plain => p.text,
            CssTokenKind::Comment => hex(0x6E7781),
            CssTokenKind::Selector => hex(0x0550AE),
            CssTokenKind::Property => hex(0x116329),
            CssTokenKind::Variable => hex(0x953800),
            CssTokenKind::HexColor => hex(0xCF222E),
            CssTokenKind::Number => hex(0x0969DA),
            CssTokenKind::Punctuation => p.text_secondary,
        }
    }
}

/// Curated CSS reference snippets shown in the toggleable reference panel.
const CSS_REFERENCE: &[(&str, &str)] = &[
    ("--vanta-background", "Main window background color"),
    ("--vanta-surface", "Sidebar, toolbar, and card surface color"),
    ("--vanta-accent", "Primary accent and active state color"),
    ("--vanta-text", "Primary foreground text color"),
    ("--vanta-text-secondary", "Muted labels and metadata text"),
    ("--vanta-border", "Subtle panel and control border color"),
    ("--vanta-glass-blur", "Backdrop blur radius (e.g. 24px)"),
    ("--vanta-radius", "Global border radius (e.g. 12px)"),
    ("--vanta-transition", "Transition duration (e.g. 200ms)"),
    (".vanta-window", "Root explorer window container"),
    (".vanta-titlebar", "Title bar and tab strip"),
    (".vanta-toolbar", "Navigation and command bar"),
    (".vanta-sidebar", "Left navigation sidebar"),
    (".vanta-file-item", "File and folder rows/cards"),
    (".vanta-button:hover", "Interactive button hover state"),
    (".vanta-menu", "Context menus and popovers"),
];

/// CSS Editor component facade.
#[derive(Clone)]
pub struct CssEditor {
    session: EditorSession,
}

impl CssEditor {
    /// Load or create the active session for `theme_id` (`None` = new custom theme).
    pub fn for_theme(theme_id: Option<&str>) -> Self {
        let wanted_key = theme_id.unwrap_or("").to_string();
        let existing = ACTIVE_SESSION.with(|cell| {
            let guard = cell.borrow();
            guard.as_ref().filter(|s| s.key.as_deref() == Some(wanted_key.as_str())).cloned()
        });
        let session = if let Some(s) = existing {
            s
        } else {
            let fresh = match theme_id.and_then(theme_manager::get_custom_theme) {
                Some(t) => EditorSession::new_edit(&t),
                None => EditorSession::new_create(),
            };
            ACTIVE_SESSION.with(|cell| *cell.borrow_mut() = Some(fresh.clone()));
            fresh
        };
        Self { session }
    }

    pub fn new_create() -> Self {
        Self { session: EditorSession::new_create() }
    }

    pub fn new_edit(theme: &CustomTheme) -> Self {
        Self { session: EditorSession::new_edit(theme) }
    }

    pub fn new_preview(theme: &CustomTheme) -> Self {
        Self { session: EditorSession::new_preview(theme) }
    }

    pub fn content(&self) -> String {
        self.session.content.clone()
    }

    pub fn mode(&self) -> CssEditorMode {
        self.session.mode
    }

    pub fn validation_result(&self) -> CssValidationResult {
        self.session.validation.clone()
    }

    /// Save the session CSS to disk (creating or updating the custom theme).
    pub fn save_session(apply_after: bool, cx: &mut App) -> Result<String, String> {
        let snapshot = ACTIVE_SESSION
            .with(|cell| cell.borrow().clone())
            .ok_or_else(|| "No active CSS editor session".to_string())?;
        if !snapshot.validation.valid {
            return Err("Fix CSS validation errors before saving".to_string());
        }

        let theme_id = if let Some(id) = snapshot.theme_id.clone() {
            let existing = theme_manager::get_custom_theme(&id).ok_or("Theme not found")?;
            let mut meta = existing.metadata.clone();
            meta.name = snapshot.name.trim().to_string();
            if meta.name.is_empty() {
                meta.name = existing.metadata.name;
            }
            meta.description = snapshot.description.clone();
            meta.updated = chrono::Utc::now().to_rfc3339();
            theme_manager::update_custom_theme(&id, Some(meta), Some(snapshot.content.clone()))?;
            id
        } else {
            let mut meta = CustomThemeMetadata::default();
            meta.name = if snapshot.name.trim().is_empty() {
                "New Custom Theme".to_string()
            } else {
                snapshot.name.trim().to_string()
            };
            meta.description = snapshot.description.clone();
            let created = theme_manager::create_custom_theme(meta, snapshot.content.clone())?;
            created.metadata.id
        };

        with_session(|s| {
            s.key = Some(theme_id.clone());
            s.theme_id = Some(theme_id.clone());
            s.mode = CssEditorMode::Edit;
            s.original_css = s.content.clone();
            s.is_dirty = false;
            s.status = Some((
                if apply_after {
                    "Kaydedildi ve uygulandı".to_string()
                } else {
                    "Kaydedildi".to_string()
                },
                false,
            ));
        });

        if apply_after {
            theme_manager::apply_and_persist(ThemeSource::Custom(theme_id.clone()), cx);
        }
        cx.refresh_windows();
        Ok(theme_id)
    }

    /// Render the integrated CSS Theme Editor panel.
    pub fn render(&self, p: &Palette, _cx: &mut App) -> AnyElement {
        let s = &self.session;
        let validation = &s.validation;
        let lines: Vec<&str> = s.content.lines().collect();
        let line_count = lines.len().max(1);
        let zoom = s.zoom_px.clamp(10.0, 18.0);
        let error_lines: Vec<usize> = validation
            .diagnostics
            .iter()
            .filter(|d| d.severity == ValidationSeverity::Error)
            .map(|d| d.line)
            .collect();

        // Parse live styles for the embedded miniature preview window.
        let resolved_preview = CssEngine::parse_static(&s.content)
            .ok()
            .map(|sheet| ResolvedThemeStyles::compile(&sheet));

        let header = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(settings_button("css-back", p, t!("← Geri"), |_, cx| {
                        let _ = theme_manager::cancel_preview();
                        clear_session();
                        crate::settings_view::close_custom_theme_editor(cx);
                    }))
                    .child(Icon::new(L::Code).text_color(p.accent))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(match s.mode {
                                CssEditorMode::Create => format!("{} — {}", t!("Yeni Tema"), s.name),
                                CssEditorMode::Edit => format!("{} — {}", t!("Düzenle"), s.name),
                                CssEditorMode::Preview => format!("{} — {}", t!("Önizle"), s.name),
                            }),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(if s.is_dirty { p.accent } else { p.text_secondary })
                            .child(if s.is_dirty {
                                t!("● Kaydedilmemiş değişiklikler")
                            } else {
                                t!("Kaydedildi")
                            }),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(if !validation.valid {
                                hex(0xFF4444).opacity(0.18)
                            } else if !validation.warnings.is_empty() {
                                hex(0xFFA500).opacity(0.18)
                            } else {
                                hex(0x28C840).opacity(0.16)
                            })
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if !validation.valid {
                                hex(0xFF5F57)
                            } else if !validation.warnings.is_empty() {
                                hex(0xFEBC2E)
                            } else {
                                hex(0x28C840)
                            })
                            .child(if !validation.valid {
                                format!("{} {}", validation.errors.len(), t!("hata"))
                            } else if !validation.warnings.is_empty() {
                                format!("{} {}", validation.warnings.len(), t!("uyarı"))
                            } else {
                                t!("CSS geçerli").to_string()
                            }),
                    ),
            );

        let toolbar = h_flex()
            .w_full()
            .gap_1()
            .flex_wrap()
            .items_center()
            .child(settings_button("css-paste", p, t!("Panodan yapıştır"), |_, cx| {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        with_session(|st| {
                            st.content = text;
                            st.is_dirty = true;
                            st.revalidate();
                            st.status = Some(("Panodan CSS yüklendi".to_string(), false));
                        });
                        cx.refresh_windows();
                    }
                }
            }))
            .child(settings_button("css-copy", p, t!("Kopyala"), |_, cx| {
                let css = with_session(|st| st.content.clone()).unwrap_or_default();
                cx.write_to_clipboard(ClipboardItem::new_string(css));
                with_session(|st| st.status = Some(("CSS panoya kopyalandı".to_string(), false)));
                cx.refresh_windows();
            }))
            .child(settings_button("css-format", p, t!("Biçimlendir"), |_, cx| {
                with_session(|st| {
                    st.content = CssEngine::format_css(&st.content);
                    st.is_dirty = true;
                    st.revalidate();
                    st.status = Some(("CSS biçimlendirildi".to_string(), false));
                });
                cx.refresh_windows();
            }))
            .child(settings_button("css-validate", p, t!("Doğrula"), |_, cx| {
                with_session(|st| {
                    st.revalidate();
                    st.status = Some((
                        if st.validation.valid {
                            "Doğrulama başarılı".to_string()
                        } else {
                            format!("{} hata bulundu", st.validation.errors.len())
                        },
                        !st.validation.valid,
                    ));
                });
                cx.refresh_windows();
            }))
            .child(settings_button("css-toggle-preview", p, if s.preview_enabled { t!("Canlı önizleme: Açık") } else { t!("Canlı önizleme: Kapalı") }, |_, cx| {
                with_session(|st| {
                    st.preview_enabled = !st.preview_enabled;
                    if st.preview_enabled && st.validation.valid {
                        let _ = theme_manager::preview_live_css(&st.content);
                    } else {
                        let _ = theme_manager::cancel_preview();
                    }
                });
                cx.refresh_windows();
            }))
            .child(settings_button("css-toggle-ref", p, if s.show_reference { t!("Referansı gizle") } else { t!("CSS referansı") }, |_, cx| {
                with_session(|st| st.show_reference = !st.show_reference);
                cx.refresh_windows();
            }))
            .child(settings_button("css-zoom-out", p, "A-", |_, cx| {
                with_session(|st| st.zoom_px = (st.zoom_px - 1.0).max(10.0));
                cx.refresh_windows();
            }))
            .child(settings_button("css-zoom-in", p, "A+", |_, cx| {
                with_session(|st| st.zoom_px = (st.zoom_px + 1.0).min(18.0));
                cx.refresh_windows();
            }));

        // Code view with line numbers and syntax colors.
        let code_lines = v_flex()
            .w_full()
            .gap(px(2.))
            .children(lines.iter().enumerate().map(|(idx, line)| {
                let line_no = idx + 1;
                let has_err = error_lines.contains(&line_no);
                let tokens = tokenize_css_line(line);
                h_flex()
                    .w_full()
                    .items_center()
                    .px_2()
                    .rounded(px(3.))
                    .bg(if has_err {
                        hex(0xFF4444).opacity(0.14)
                    } else {
                        Hsla::transparent_black()
                    })
                    .child(
                        div()
                            .w(px(32.))
                            .flex_shrink_0()
                            .pr_2()
                            .text_color(if has_err { hex(0xFF5F57) } else { p.text_tertiary })
                            .text_size(px(zoom))
                            .child(format!("{line_no:>3}")),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .children(tokens.into_iter().map(|(kind, text)| {
                                div()
                                    .text_size(px(zoom))
                                    .text_color(token_color(kind, p))
                                    .child(text)
                            })),
                    )
            }));

        let code_panel = v_flex()
            .flex_1()
            .min_w_0()
            .min_h(px(300.))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .rounded(theme::RADIUS)
            .overflow_hidden()
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(p.border)
                    .justify_between()
                    .items_center()
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("theme.css · {line_count} lines · {zoom:.0}px")))
                    .child(div().text_xs().text_color(p.text_tertiary).child(t!("Değişiklik için Panodan yapıştır veya dışarıda düzenle"))),
            )
            .child(div().flex_1().p_2().child(code_lines));

        let preview_panel = render_live_preview_card(p, resolved_preview.as_ref(), validation);

        let diagnostics_panel = (!validation.diagnostics.is_empty()).then(|| {
            v_flex()
                .w_full()
                .p_3()
                .gap_1()
                .rounded(theme::RADIUS_SM)
                .bg(p.card_bg)
                .border_1()
                .border_color(p.border)
                .children(validation.diagnostics.iter().take(6).map(|d| {
                    let is_err = d.severity == ValidationSeverity::Error;
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_xs()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_err { hex(0xFF5F57) } else { hex(0xFEBC2E) })
                                .child(format!("{}:{}:", d.line, d.column)),
                        )
                        .child(div().text_color(p.text_secondary).child(d.message.clone()))
                }))
        });

        let reference_panel = s.show_reference.then(|| {
            v_flex()
                .w_full()
                .p_3()
                .gap_1()
                .rounded(theme::RADIUS_SM)
                .bg(p.card_bg)
                .border_1()
                .border_color(p.border)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(t!("Vanta CSS değişkenleri ve seçiciler")),
                )
                .children(CSS_REFERENCE.iter().map(|(token, desc)| {
                    h_flex()
                        .gap_2()
                        .text_xs()
                        .child(div().w(px(190.)).flex_shrink_0().text_color(p.accent).child(*token))
                        .child(div().text_color(p.text_secondary).child(*desc))
                }))
        });

        let footer = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .text_color(
                        s.status
                            .as_ref()
                            .map(|(_, err)| if *err { hex(0xFF5F57) } else { p.text_secondary })
                            .unwrap_or(p.text_tertiary),
                    )
                    .child(
                        s.status
                            .as_ref()
                            .map(|(m, _)| m.clone())
                            .unwrap_or_else(|| t!("Hazır").to_string()),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(settings_button("css-reset", p, t!("Sıfırla"), |_, cx| {
                        with_session(|st| {
                            st.content = st.original_css.clone();
                            st.is_dirty = false;
                            st.revalidate();
                            st.status = Some(("Orijinal CSS geri yüklendi".to_string(), false));
                        });
                        cx.refresh_windows();
                    }))
                    .child(settings_button("css-cancel-preview", p, t!("Önizlemeyi iptal et"), |_, cx| {
                        let _ = theme_manager::cancel_preview();
                        with_session(|st| st.status = Some(("Önizleme iptal edildi".to_string(), false)));
                        cx.refresh_windows();
                    }))
                    .child(settings_button("css-save-only", p, t!("Kaydet"), |_, cx| {
                        if let Err(e) = CssEditor::save_session(false, cx) {
                            with_session(|st| st.status = Some((e, true)));
                            cx.refresh_windows();
                        }
                    }))
                    .child(settings_button_primary("css-save-apply", p, t!("Kaydet ve Uygula"), |_, cx| {
                        if let Err(e) = CssEditor::save_session(true, cx) {
                            with_session(|st| st.status = Some((e, true)));
                            cx.refresh_windows();
                        }
                    })),
            );

        v_flex()
            .w_full()
            .gap_3()
            .p_4()
            .rounded(theme::RADIUS)
            .bg(p.window_bg)
            .border_1()
            .border_color(p.border)
            .child(header)
            .child(toolbar)
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_stretch()
                    .child(code_panel)
                    .child(preview_panel),
            )
            .when_some(diagnostics_panel, |el, panel| el.child(panel))
            .when_some(reference_panel, |el, panel| el.child(panel))
            .child(footer)
            .into_any_element()
    }
}

fn render_live_preview_card(
    p: &Palette,
    resolved: Option<&ResolvedThemeStyles>,
    validation: &CssValidationResult,
) -> AnyElement {
    let mut preview_p = *p;
    if let Some(styles) = resolved {
        styles.apply_to_palette(&mut preview_p);
    }

    v_flex()
        .w(px(280.))
        .flex_shrink_0()
        .p_3()
        .gap_2()
        .bg(p.card_bg)
        .border_1()
        .border_color(p.border)
        .rounded(theme::RADIUS)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(t!("Canlı Önizleme")),
        )
        .child(
            if validation.valid {
                v_flex()
                    .flex_1()
                    .rounded(theme::RADIUS_SM)
                    .overflow_hidden()
                    .bg(preview_p.window_bg)
                    .border_1()
                    .border_color(preview_p.border)
                    .child(
                        h_flex()
                            .h(px(24.))
                            .px_2()
                            .items_center()
                            .justify_between()
                            .bg(preview_p.titlebar_bg)
                            .border_b_1()
                            .border_color(preview_p.border)
                            .child(div().text_xs().text_color(preview_p.text).child("Vanta"))
                            .child(div().w(px(26.)).h(px(6.)).rounded_full().bg(preview_p.accent)),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h(px(170.))
                            .child(
                                v_flex()
                                    .w(px(74.))
                                    .p_2()
                                    .gap_1()
                                    .bg(preview_p.sidebar_bg)
                                    .border_r_1()
                                    .border_color(preview_p.border)
                                    .child(div().h(px(14.)).w_full().rounded(px(4.)).bg(preview_p.accent.opacity(0.24)))
                                    .child(div().h(px(8.)).w(px(48.)).rounded(px(3.)).bg(preview_p.text_secondary.opacity(0.32)))
                                    .child(div().h(px(8.)).w(px(42.)).rounded(px(3.)).bg(preview_p.text_secondary.opacity(0.24)))
                                    .child(div().h(px(8.)).w(px(50.)).rounded(px(3.)).bg(preview_p.text_secondary.opacity(0.20))),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_2()
                                    .gap_2()
                                    .bg(preview_p.content_bg)
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .child(div().flex_1().h(px(34.)).rounded(px(5.)).bg(preview_p.tile_bg).border_1().border_color(preview_p.border))
                                            .child(div().flex_1().h(px(34.)).rounded(px(5.)).bg(preview_p.tile_bg).border_1().border_color(preview_p.border)),
                                    )
                                    .child(div().h(px(18.)).w_full().rounded(px(4.)).bg(preview_p.accent.opacity(0.20)).border_1().border_color(preview_p.accent.opacity(0.45)))
                                    .child(div().h(px(10.)).w(px(120.)).rounded(px(3.)).bg(preview_p.text_secondary.opacity(0.28)))
                                    .child(div().h(px(10.)).w(px(96.)).rounded(px(3.)).bg(preview_p.text_secondary.opacity(0.20))),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .p_3()
                    .text_xs()
                    .text_color(hex(0xFF5F57))
                    .child(t!("Önizleme için CSS hatalarını düzeltin."))
                    .into_any_element()
            },
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_css_editor_creation_and_modes() {
        let editor = CssEditor::new_create();
        assert_eq!(editor.mode(), CssEditorMode::Create);
        assert!(editor.validation_result().valid);

        let theme = CustomTheme::new(
            CustomThemeMetadata::default(),
            ":root { --vanta-accent: #ff7900; }\n.vanta-window { background: #101014; }".to_string(),
        );
        let edit = CssEditor::new_edit(&theme);
        assert_eq!(edit.mode(), CssEditorMode::Edit);
        assert!(edit.validation_result().valid);

        let prev = CssEditor::new_preview(&theme);
        assert_eq!(prev.mode(), CssEditorMode::Preview);
    }

    #[test]
    fn test_css_tokenizer_identifies_tokens() {
        let comment = tokenize_css_line("/* header */");
        assert_eq!(comment[0].0, CssTokenKind::Comment);

        let var_decl = tokenize_css_line("  --vanta-accent: #ff7900;");
        assert!(var_decl.iter().any(|(k, _)| *k == CssTokenKind::Variable));
        assert!(var_decl.iter().any(|(k, _)| *k == CssTokenKind::HexColor));

        let sel = tokenize_css_line(".vanta-sidebar {");
        assert_eq!(sel[0].0, CssTokenKind::Selector);
    }
}
