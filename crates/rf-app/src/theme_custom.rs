//! Custom Theme Metadata, Storage Models, and Package Types for Vanta
//!
//! Defines the data model for user-created CSS themes, validation diagnostics,
//! theme packages (`.vantatheme` / directory / standalone `.css`), and sorting/filtering.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// CSS custom properties (`--var: value`) extracted from `:root` or injected by a theme.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CssVariables {
    pub vars: HashMap<String, String>,
}

impl CssVariables {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: String, value: String) {
        self.vars.insert(key, value);
    }

    pub fn get(&self, key: &str) -> Option<&String> {
        self.vars.get(key)
    }

    pub fn to_css(&self) -> String {
        let mut keys: Vec<&String> = self.vars.keys().collect();
        keys.sort();
        let mut css = String::from(":root {\n");
        for key in keys {
            if let Some(value) = self.vars.get(key) {
                css.push_str(&format!("  {key}: {value};\n"));
            }
        }
        css.push_str("}\n");
        css
    }
}

/// Custom theme metadata stored in `theme.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomThemeMetadata {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default = "default_vanta_compat")]
    pub vanta_version: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub preview_image: Option<String>,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

fn default_vanta_compat() -> String {
    ">=1.3.0".to_string()
}

/// Generate a safe, collision-resistant theme identifier from a display name.
pub fn slugify_theme_id(name: &str) -> String {
    let mut slug = String::with_capacity(name.len().max(12));
    let mut last_dash = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        let ts = chrono::Utc::now().timestamp_millis();
        format!("theme-{ts}")
    } else if slug.len() > 48 {
        slug[..48].trim_end_matches('-').to_string()
    } else {
        slug
    }
}

/// Validate a theme ID against path traversal and unsafe filesystem characters.
pub fn is_valid_theme_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id != "."
        && id != ".."
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Default for CustomThemeMetadata {
    fn default() -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        let ts = chrono::Utc::now().timestamp_millis();
        Self {
            id: format!("custom-{ts}"),
            name: "New Theme".to_string(),
            description: String::new(),
            version: default_version(),
            author: None,
            vanta_version: default_vanta_compat(),
            created: now.clone(),
            updated: now,
            tags: Vec::new(),
            preview_image: None,
        }
    }
}

/// A complete custom CSS theme on disk (`theme.json` + `theme.css` + optional `preview.png`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomTheme {
    pub metadata: CustomThemeMetadata,
    pub css: String,
    #[serde(skip)]
    pub variables: CssVariables,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub preview_png: Option<PathBuf>,
}

impl CustomTheme {
    /// Load a custom theme from a directory containing `theme.json` and `theme.css`.
    pub fn load(dir: &Path) -> Option<Self> {
        let metadata_path = dir.join("theme.json");
        let css_path = dir.join("theme.css");

        if !metadata_path.is_file() || !css_path.is_file() {
            return None;
        }

        let metadata_json = fs::read_to_string(&metadata_path).ok()?;
        let metadata: CustomThemeMetadata = serde_json::from_str(&metadata_json).ok()?;
        if !is_valid_theme_id(&metadata.id) {
            log::warn!("Skipping custom theme with unsafe id {:?} in {}", metadata.id, dir.display());
            return None;
        }
        let css = fs::read_to_string(&css_path).ok()?;
        let variables = crate::css_engine::CssEngine::extract_root_variables(&css);
        let preview_png = metadata
            .preview_image
            .as_deref()
            .filter(|p| !p.contains("..") && !p.contains('/') && !p.contains('\\'))
            .map(|p| dir.join(p))
            .filter(|p| p.is_file())
            .or_else(|| {
                let fallback = dir.join("preview.png");
                fallback.is_file().then_some(fallback)
            });

        Some(Self {
            metadata,
            css,
            variables,
            path: dir.to_path_buf(),
            preview_png,
        })
    }

    /// Save theme to its directory.
    pub fn save(&self) -> Result<(), String> {
        if self.path.as_os_str().is_empty() {
            return Err("Theme path is not set".to_string());
        }
        self.save_to(&self.path)
    }

    /// Save theme to a specific directory.
    pub fn save_to(&self, dir: &Path) -> Result<(), String> {
        if !is_valid_theme_id(&self.metadata.id) {
            return Err(format!("Unsafe theme ID '{}'", self.metadata.id));
        }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;

        let mut metadata = self.metadata.clone();
        metadata.updated = chrono::Utc::now().to_rfc3339();
        if metadata.created.is_empty() {
            metadata.created = metadata.updated.clone();
        }

        let metadata_json = serde_json::to_string_pretty(&metadata).map_err(|e| e.to_string())?;
        fs::write(dir.join("theme.json"), metadata_json).map_err(|e| e.to_string())?;
        fs::write(dir.join("theme.css"), &self.css).map_err(|e| e.to_string())?;

        if let Some(src_preview) = &self.preview_png {
            let dest_preview = dir.join("preview.png");
            if src_preview != &dest_preview && src_preview.is_file() {
                let _ = fs::copy(src_preview, dest_preview);
            }
        }

        Ok(())
    }

    /// Create a new custom theme in memory.
    pub fn new(metadata: CustomThemeMetadata, css: String) -> Self {
        let variables = crate::css_engine::CssEngine::extract_root_variables(&css);
        Self {
            metadata,
            css,
            variables,
            path: PathBuf::new(),
            preview_png: None,
        }
    }

    /// Validate theme metadata and CSS presence.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        if !is_valid_theme_id(&self.metadata.id) {
            errors.push("Theme ID must be 1-64 ASCII alphanumeric, '-', or '_' characters".to_string());
        }
        if self.metadata.name.trim().is_empty() {
            errors.push("Theme name cannot be empty".to_string());
        }
        if self.css.trim().is_empty() {
            errors.push("CSS cannot be empty".to_string());
        }

        let css_check = crate::css_engine::CssEngine::validate_static(&self.css);
        for d in css_check.diagnostics {
            if matches!(d.severity, ValidationSeverity::Error) {
                errors.push(format!("Line {}:{}: {}", d.line, d.column, d.message));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// First `max_lines` lines of CSS for compact previews.
    pub fn preview(&self, max_lines: usize) -> String {
        self.css.lines().take(max_lines).collect::<Vec<_>>().join("\n")
    }

    /// Approximate size in bytes.
    pub fn size(&self) -> usize {
        self.css.len() + self.metadata.name.len() + self.metadata.description.len()
    }
}

/// CSS diagnostic item (line, column, severity, message).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CssValidationError {
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub severity: ValidationSeverity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationSeverity {
    Error,
    Warning,
    Info,
}

/// CSS editor state (for tests and inspection).
#[derive(Debug, Clone, Default)]
pub struct CssEditorState {
    pub content: String,
    pub cursor_position: usize,
    pub selection: Option<(usize, usize)>,
    pub validation_errors: Vec<CssValidationError>,
    pub is_dirty: bool,
    pub theme_id: Option<String>,
}

/// Exported `.vantatheme` manifest metadata (optional helper inside zip packages).
#[derive(Debug, Serialize, Deserialize)]
pub struct ThemePackageManifest {
    pub format_version: u32,
    pub exported_at: String,
    pub vanta_version: String,
}

/// Theme package representation.
#[derive(Debug, Serialize, Deserialize)]
pub struct ThemePackage {
    pub manifest: ThemePackageManifest,
    pub theme: CustomTheme,
    pub assets: HashMap<String, Vec<u8>>,
}

/// Theme category for UI filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeCategory {
    Builtin,
    Custom,
    Imported,
    #[default]
    All,
}

impl ThemeCategory {
    pub fn label(&self) -> &'static str {
        match self {
            ThemeCategory::Builtin => "Built-in",
            ThemeCategory::Custom => "Custom",
            ThemeCategory::Imported => "Imported",
            ThemeCategory::All => "All",
        }
    }
}

/// Theme sort order for UI filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeSort {
    #[default]
    Name,
    DateCreated,
    DateModified,
    Author,
}

impl ThemeSort {
    pub fn label(&self) -> &'static str {
        match self {
            ThemeSort::Name => "Name",
            ThemeSort::DateCreated => "Date Created",
            ThemeSort::DateModified => "Date Modified",
            ThemeSort::Author => "Author",
        }
    }
}

/// Theme filter for UI lists.
#[derive(Debug, Clone, Default)]
pub struct ThemeFilter {
    pub category: ThemeCategory,
    pub search_query: String,
    pub sort_by: ThemeSort,
    pub show_active_only: bool,
}
