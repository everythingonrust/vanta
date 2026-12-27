//! Centralized Theme Manager for Vanta
//!
//! Coordinates built-in themes (`macOS File Explorer`, `More Liquid Glass`, `Black & White Full Glass`),
//! user-created CSS themes (`<app_dir>/custom-themes/<id>/`), live preview & rollback,
//! `.css` / directory / `.vantatheme` zip package import & export, and settings persistence.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::css_engine::{CssEngine, css_engine};
use crate::theme_custom::{
    CssVariables, CustomTheme, CustomThemeMetadata, is_valid_theme_id, slugify_theme_id,
};

/// Maximum uncompressed CSS / manifest size inside an imported `.vantatheme` package.
const MAX_PKG_ENTRY_BYTES: u64 = 1024 * 1024;
/// Maximum `preview.png` size inside an imported package (4 MiB).
const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;

/// Built-in theme identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BuiltinTheme {
    /// macOS File Explorer inspired theme (Finder aesthetics, light & dark).
    MacOs,
    /// Advanced Liquid Glass theme (layered translucency, highlights, fluid motion).
    LiquidGlass,
    /// Black & White Full Glass theme (deep black + transparent white glass with white outlines).
    BlackWhiteGlass,
}

impl BuiltinTheme {
    pub fn id(&self) -> &'static str {
        match self {
            BuiltinTheme::MacOs => "macos",
            BuiltinTheme::LiquidGlass => "liquid-glass",
            BuiltinTheme::BlackWhiteGlass => "black-white-glass",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "macos" => Some(BuiltinTheme::MacOs),
            "liquid-glass" => Some(BuiltinTheme::LiquidGlass),
            "black-white-glass" => Some(BuiltinTheme::BlackWhiteGlass),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            BuiltinTheme::MacOs => "macOS File Explorer",
            BuiltinTheme::LiquidGlass => "More Liquid Glass",
            BuiltinTheme::BlackWhiteGlass => "Black & White Full Glass",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            BuiltinTheme::MacOs => {
                "Finder-inspired window controls, pill toolbar, translucent sidebar, and refined light & dark palettes."
            }
            BuiltinTheme::LiquidGlass => {
                "Layered translucent glass surfaces, specular highlights, depth shadows, and fluid reduced-motion-aware transitions."
            }
            BuiltinTheme::BlackWhiteGlass => {
                "Monochromatic full-glass look: deep black glass in dark mode and transparent white glass with crisp white outlines in light mode."
            }
        }
    }

    pub fn tags(&self) -> &'static [&'static str] {
        match self {
            BuiltinTheme::MacOs => &["Finder", "Light & Dark", "Rounded"],
            BuiltinTheme::LiquidGlass => &["Translucent", "Blur", "Animated"],
            BuiltinTheme::BlackWhiteGlass => &["Monochrome", "Full Glass", "High Contrast"],
        }
    }

    pub fn preview_colors(&self) -> Vec<&'static str> {
        match self {
            BuiltinTheme::MacOs => vec!["#007AFF", "#F5F5F7", "#FFFFFF", "#1D1D1F"],
            BuiltinTheme::LiquidGlass => vec!["#FF7900", "#101014", "#282832", "#FFFFFF"],
            BuiltinTheme::BlackWhiteGlass => vec!["#000000", "#141414", "#D8D8D8", "#FFFFFF"],
        }
    }

    pub fn all() -> Vec<BuiltinTheme> {
        vec![
            BuiltinTheme::MacOs,
            BuiltinTheme::LiquidGlass,
            BuiltinTheme::BlackWhiteGlass,
        ]
    }
}

/// Active theme source (`Default` = Vanta standard theme).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum ThemeSource {
    #[default]
    Default,
    Builtin(BuiltinTheme),
    Custom(String),
}

impl ThemeSource {
    pub fn id(&self) -> String {
        match self {
            ThemeSource::Default => String::new(),
            ThemeSource::Builtin(b) => format!("builtin:{}", b.id()),
            ThemeSource::Custom(id) => format!("custom:{id}"),
        }
    }

    pub fn parse_id(raw: &str) -> Self {
        let s = raw.trim();
        if s.is_empty() {
            return ThemeSource::Default;
        }
        if let Some(rest) = s.strip_prefix("builtin:") {
            return BuiltinTheme::from_id(rest)
                .map(ThemeSource::Builtin)
                .unwrap_or(ThemeSource::Default);
        }
        if let Some(rest) = s.strip_prefix("custom:") {
            if is_valid_theme_id(rest) {
                return ThemeSource::Custom(rest.to_string());
            }
        }
        ThemeSource::Default
    }

    pub fn display_name(&self) -> String {
        match self {
            ThemeSource::Default => "Vanta Default".to_string(),
            ThemeSource::Builtin(b) => b.name().to_string(),
            ThemeSource::Custom(id) => id.clone(),
        }
    }
}

/// Result of applying or previewing a theme.
#[derive(Debug, Clone)]
pub struct ThemeApplicationResult {
    pub success: bool,
    pub message: String,
    pub requires_restart: bool,
}

/// Centralized theme manager.
pub struct ThemeManager {
    active_theme: RwLock<ThemeSource>,
    previewing: RwLock<Option<ThemeSource>>,
    css_engine: Arc<CssEngine>,
    custom_themes: RwLock<HashMap<String, CustomTheme>>,
    listeners: Mutex<Vec<Box<dyn Fn(&ThemeSource) + Send + Sync>>>,
    themes_dir: PathBuf,
}

impl ThemeManager {
    pub fn new() -> Self {
        Self::with_dir(Self::default_themes_directory())
    }

    pub fn with_dir(themes_dir: PathBuf) -> Self {
        let manager = Self {
            active_theme: RwLock::new(ThemeSource::Default),
            previewing: RwLock::new(None),
            css_engine: css_engine(),
            custom_themes: RwLock::new(HashMap::new()),
            listeners: Mutex::new(Vec::new()),
            themes_dir,
        };
        manager.discover_custom_themes();
        manager
    }

    pub fn themes_dir(&self) -> &Path {
        &self.themes_dir
    }

    fn default_themes_directory() -> PathBuf {
        crate::settings::app_dir()
            .map(|d| d.join("custom-themes"))
            .unwrap_or_else(|| PathBuf::from(".").join("custom-themes"))
    }

    /// Scan `custom-themes/` directory on disk and load valid theme folders.
    pub fn discover_custom_themes(&self) {
        if !self.themes_dir.exists() {
            let _ = fs::create_dir_all(&self.themes_dir);
            return;
        }
        let mut loaded = HashMap::new();
        if let Ok(entries) = fs::read_dir(&self.themes_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(theme) = CustomTheme::load(&path) {
                        loaded.insert(theme.metadata.id.clone(), theme);
                    }
                }
            }
        }
        *self.custom_themes.write().unwrap() = loaded;
    }

    pub fn active_theme(&self) -> ThemeSource {
        self.active_theme.read().unwrap().clone()
    }

    pub fn previewed_theme(&self) -> Option<ThemeSource> {
        self.previewing.read().unwrap().clone()
    }

    pub fn is_previewing(&self) -> bool {
        self.previewing.read().unwrap().is_some()
    }

    /// Apply and commit a theme as active (clears any temporary preview state).
    pub fn set_active_theme(&self, source: ThemeSource) -> ThemeApplicationResult {
        if let ThemeSource::Custom(id) = &source {
            if !self.custom_themes.read().unwrap().contains_key(id) {
                return ThemeApplicationResult {
                    success: false,
                    message: format!("Custom theme '{id}' not found"),
                    requires_restart: false,
                };
            }
        }

        let res = self.apply_source_internal(&source);
        if res.success {
            *self.previewing.write().unwrap() = None;
            self.css_engine.clear_preview();
            *self.active_theme.write().unwrap() = source.clone();
            self.notify_listeners(&source);
        }
        res
    }

    /// Preview a theme on the live application without changing the committed active theme.
    pub fn preview_theme(&self, source: ThemeSource) -> ThemeApplicationResult {
        let res = self.apply_source_internal(&source);
        if res.success {
            *self.previewing.write().unwrap() = Some(source);
        }
        res
    }

    /// Preview raw CSS from the editor on the live application without saving or committing.
    pub fn preview_live_css(&self, css: &str) -> Result<(), String> {
        self.css_engine.set_preview_css(css)?;
        crate::theme_builtin::clear_builtin_theme();
        *self.previewing.write().unwrap() = Some(ThemeSource::Custom("__live_preview__".into()));
        Ok(())
    }

    /// Cancel an active preview and restore the committed active theme.
    pub fn cancel_preview(&self) -> ThemeApplicationResult {
        *self.previewing.write().unwrap() = None;
        self.css_engine.clear_preview();
        let committed = self.active_theme();
        self.apply_source_internal(&committed)
    }

    fn apply_source_internal(&self, source: &ThemeSource) -> ThemeApplicationResult {
        self.css_engine.clear_preview();
        match source {
            ThemeSource::Default => {
                crate::theme_builtin::clear_builtin_theme();
                self.css_engine.clear_css();
                ThemeApplicationResult {
                    success: true,
                    message: "Restored Vanta default appearance".to_string(),
                    requires_restart: false,
                }
            }
            ThemeSource::Builtin(builtin) => {
                self.css_engine.clear_css();
                crate::theme_builtin::apply_builtin_theme(*builtin);
                let vars = crate::theme_builtin::builtin_theme_css_variables(*builtin);
                self.css_engine.apply_variables(&vars);
                ThemeApplicationResult {
                    success: true,
                    message: format!("Applied built-in theme: {}", builtin.name()),
                    requires_restart: false,
                }
            }
            ThemeSource::Custom(id) => {
                let css_opt = self
                    .custom_themes
                    .read()
                    .unwrap()
                    .get(id)
                    .map(|t| (t.metadata.name.clone(), t.css.clone()));
                let Some((name, css)) = css_opt else {
                    return ThemeApplicationResult {
                        success: false,
                        message: format!("Custom theme '{id}' not found"),
                        requires_restart: false,
                    };
                };
                if let Err(err) = self.css_engine.apply_css(&css) {
                    return ThemeApplicationResult {
                        success: false,
                        message: format!("Invalid CSS: {err}"),
                        requires_restart: false,
                    };
                }
                crate::theme_builtin::clear_builtin_theme();
                ThemeApplicationResult {
                    success: true,
                    message: format!("Applied custom theme: {name}"),
                    requires_restart: false,
                }
            }
        }
    }

    pub fn available_themes(&self) -> Vec<ThemeSource> {
        let mut out = vec![ThemeSource::Default];
        for b in BuiltinTheme::all() {
            out.push(ThemeSource::Builtin(b));
        }
        for id in self.custom_themes.read().unwrap().keys() {
            out.push(ThemeSource::Custom(id.clone()));
        }
        out
    }

    pub fn builtin_themes(&self) -> Vec<BuiltinTheme> {
        BuiltinTheme::all()
    }

    pub fn custom_themes(&self) -> Vec<CustomTheme> {
        let mut list: Vec<CustomTheme> = self.custom_themes.read().unwrap().values().cloned().collect();
        list.sort_by(|a, b| a.metadata.name.to_lowercase().cmp(&b.metadata.name.to_lowercase()));
        list
    }

    pub fn get_custom_theme(&self, id: &str) -> Option<CustomTheme> {
        self.custom_themes.read().unwrap().get(id).cloned()
    }

    fn unique_id(&self, base_name: &str) -> String {
        let base = slugify_theme_id(base_name);
        let themes = self.custom_themes.read().unwrap();
        if !themes.contains_key(&base) && !self.themes_dir.join(&base).exists() {
            return base;
        }
        for i in 2..=9999 {
            let candidate = format!("{base}-{i}");
            if !themes.contains_key(&candidate) && !self.themes_dir.join(&candidate).exists() {
                return candidate;
            }
        }
        format!("{base}-{}", chrono::Utc::now().timestamp_millis())
    }

    /// Create and persist a new custom theme.
    pub fn create_custom_theme(
        &self,
        mut metadata: CustomThemeMetadata,
        css: String,
    ) -> Result<CustomTheme, String> {
        let validation = self.css_engine.validate(&css);
        if !validation.valid {
            return Err(format!("Invalid CSS: {}", validation.errors.join("; ")));
        }
        if metadata.name.trim().is_empty() {
            return Err("Theme name cannot be empty".to_string());
        }
        if !is_valid_theme_id(&metadata.id)
            || self.custom_themes.read().unwrap().contains_key(&metadata.id)
        {
            metadata.id = self.unique_id(&metadata.name);
        }
        let theme_dir = self.themes_dir.join(&metadata.id);
        if theme_dir.exists() {
            metadata.id = self.unique_id(&metadata.name);
        }
        let theme_dir = self.themes_dir.join(&metadata.id);
        let now = chrono::Utc::now().to_rfc3339();
        if metadata.created.is_empty() {
            metadata.created = now.clone();
        }
        metadata.updated = now;

        let variables = CssEngine::extract_root_variables(&css);
        let theme = CustomTheme {
            metadata,
            css,
            variables,
            path: theme_dir,
            preview_png: None,
        };
        theme.save()?;
        self.custom_themes
            .write()
            .unwrap()
            .insert(theme.metadata.id.clone(), theme.clone());
        Ok(theme)
    }

    /// Update an existing custom theme (re-applies live if it is currently active).
    pub fn update_custom_theme(
        &self,
        id: &str,
        metadata: Option<CustomThemeMetadata>,
        css: Option<String>,
    ) -> Result<CustomTheme, String> {
        let updated_theme = {
            let mut themes = self.custom_themes.write().unwrap();
            let theme = themes.get_mut(id).ok_or_else(|| format!("Theme '{id}' not found"))?;
            if let Some(new_css) = css {
                let validation = self.css_engine.validate(&new_css);
                if !validation.valid {
                    return Err(format!("Invalid CSS: {}", validation.errors.join("; ")));
                }
                theme.css = new_css;
                theme.variables = CssEngine::extract_root_variables(&theme.css);
            }
            if let Some(mut meta) = metadata {
                meta.id = id.to_string(); // Keep directory ID immutable
                if meta.name.trim().is_empty() {
                    return Err("Theme name cannot be empty".to_string());
                }
                theme.metadata = meta;
            }
            theme.metadata.updated = chrono::Utc::now().to_rfc3339();
            theme.save()?;
            theme.clone()
        };

        if matches!(self.active_theme(), ThemeSource::Custom(ref active_id) if active_id == id) {
            let _ = self.apply_source_internal(&ThemeSource::Custom(id.to_string()));
        }
        Ok(updated_theme)
    }

    /// Delete a custom theme; if active, cleanly resets active theme to Default first.
    pub fn delete_custom_theme(&self, id: &str) -> Result<(), String> {
        if !is_valid_theme_id(id) {
            return Err("Invalid theme ID".to_string());
        }
        let was_active = matches!(self.active_theme(), ThemeSource::Custom(ref a) if a == id);
        if was_active {
            self.set_active_theme(ThemeSource::Default);
        }

        let theme_dir = self.themes_dir.join(id);
        if theme_dir.exists() {
            fs::remove_dir_all(&theme_dir).map_err(|e| e.to_string())?;
        }
        self.custom_themes.write().unwrap().remove(id);
        Ok(())
    }

    /// Duplicate an existing custom theme into a new editable copy.
    pub fn duplicate_custom_theme(
        &self,
        id: &str,
        new_id: Option<String>,
        new_name: Option<String>,
    ) -> Result<CustomTheme, String> {
        let src = self
            .get_custom_theme(id)
            .ok_or_else(|| format!("Theme '{id}' not found"))?;
        let name = new_name.unwrap_or_else(|| format!("{} Copy", src.metadata.name));
        let mut meta = src.metadata.clone();
        meta.id = new_id
            .filter(|i| is_valid_theme_id(i))
            .unwrap_or_else(|| self.unique_id(&name));
        meta.name = name;
        meta.created = chrono::Utc::now().to_rfc3339();
        meta.updated = meta.created.clone();
        self.create_custom_theme(meta, src.css)
    }

    /// Duplicate a built-in theme into an editable custom CSS theme.
    pub fn duplicate_builtin_to_custom(&self, builtin: BuiltinTheme) -> Result<CustomTheme, String> {
        let name = format!("{} Custom", builtin.name());
        let mut meta = CustomThemeMetadata::default();
        meta.id = self.unique_id(&name);
        meta.name = name;
        meta.description = format!("Customized copy of {}", builtin.name());
        meta.tags = builtin.tags().iter().map(|s| s.to_string()).collect();
        let css = crate::theme_builtin::builtin_theme_css(builtin);
        self.create_custom_theme(meta, css)
    }

    /// Import a theme from:
    /// - A directory containing `theme.json` + `theme.css`
    /// - A standalone `.css` file
    /// - A `.vantatheme` or `.zip` theme package
    pub fn import_theme(&self, path: &Path) -> Result<CustomTheme, String> {
        if path.is_dir() {
            let loaded = CustomTheme::load(path)
                .ok_or_else(|| "Directory must contain valid theme.json and theme.css".to_string())?;
            let validation = self.css_engine.validate(&loaded.css);
            if !validation.valid {
                return Err(format!("Invalid CSS in theme package: {}", validation.errors.join("; ")));
            }
            let mut meta = loaded.metadata;
            if self.custom_themes.read().unwrap().contains_key(&meta.id)
                || self.themes_dir.join(&meta.id).exists()
            {
                meta.id = self.unique_id(&meta.name);
            }
            let created = self.create_custom_theme(meta, loaded.css)?;
            if let Some(prev) = loaded.preview_png {
                if prev.is_file() {
                    let _ = fs::copy(prev, created.path.join("preview.png"));
                }
            }
            return Ok(created);
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "css" => {
                let meta_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                if meta_len > MAX_PKG_ENTRY_BYTES {
                    return Err("CSS file exceeds maximum allowed size (1 MiB)".to_string());
                }
                let css = fs::read_to_string(path).map_err(|e| e.to_string())?;
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Imported Theme")
                    .to_string();
                let mut metadata = CustomThemeMetadata::default();
                metadata.id = self.unique_id(&stem);
                metadata.name = stem;
                metadata.description = "Imported CSS theme".to_string();
                self.create_custom_theme(metadata, css)
            }
            "vantatheme" | "zip" => self.import_zip_package(path),
            _ => Err("Unsupported format. Expected a .css file, .vantatheme/.zip package, or theme folder.".to_string()),
        }
    }

    fn import_zip_package(&self, zip_path: &Path) -> Result<CustomTheme, String> {
        let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Malformed theme package: {e}"))?;

        let mut theme_json: Option<String> = None;
        let mut theme_css: Option<String> = None;
        let mut preview_bytes: Option<Vec<u8>> = None;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            // Security: verify path contains no traversal or absolute components
            let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
            if name.starts_with('/') || name.contains("..") || name.contains(':') {
                return Err(format!("Blocked unsafe path '{name}' inside theme package"));
            }
            let file_name = name.rsplit('/').next().unwrap_or("");
            match file_name {
                "theme.json" => {
                    if entry.size() > MAX_PKG_ENTRY_BYTES {
                        return Err("theme.json exceeds size limit".to_string());
                    }
                    let mut buf = String::new();
                    entry.take(MAX_PKG_ENTRY_BYTES).read_to_string(&mut buf).map_err(|e| e.to_string())?;
                    theme_json = Some(buf);
                }
                "theme.css" => {
                    if entry.size() > MAX_PKG_ENTRY_BYTES {
                        return Err("theme.css exceeds size limit".to_string());
                    }
                    let mut buf = String::new();
                    entry.take(MAX_PKG_ENTRY_BYTES).read_to_string(&mut buf).map_err(|e| e.to_string())?;
                    theme_css = Some(buf);
                }
                "preview.png" => {
                    if entry.size() <= MAX_PREVIEW_BYTES {
                        let mut buf = Vec::new();
                        if entry.take(MAX_PREVIEW_BYTES).read_to_end(&mut buf).is_ok() {
                            preview_bytes = Some(buf);
                        }
                    }
                }
                _ => {} // Ignore extraneous files instead of unpacking arbitrary binaries
            }
        }

        let json_str = theme_json.ok_or("Theme package is missing theme.json")?;
        let css_str = theme_css.ok_or("Theme package is missing theme.css")?;
        let mut metadata: CustomThemeMetadata =
            serde_json::from_str(&json_str).map_err(|e| format!("Invalid theme.json: {e}"))?;
        if !is_valid_theme_id(&metadata.id)
            || self.custom_themes.read().unwrap().contains_key(&metadata.id)
        {
            metadata.id = self.unique_id(&metadata.name);
        }

        let mut theme = self.create_custom_theme(metadata, css_str)?;
        if let Some(png) = preview_bytes {
            let dest = theme.path.join("preview.png");
            if fs::write(&dest, png).is_ok() {
                theme.preview_png = Some(dest);
            }
        }
        Ok(theme)
    }

    /// Export a custom theme as:
    /// - standalone `.css` (if `dest` ends with `.css`)
    /// - `.vantatheme` / `.zip` archive (if `dest` ends with `.vantatheme` or `.zip`)
    /// - directory containing `theme.json` + `theme.css`
    pub fn export_theme(&self, id: &str, dest: &Path) -> Result<(), String> {
        let theme = self
            .get_custom_theme(id)
            .ok_or_else(|| format!("Theme '{id}' not found"))?;
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "css" => {
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(dest, &theme.css).map_err(|e| e.to_string())
            }
            "vantatheme" | "zip" => {
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let file = fs::File::create(dest).map_err(|e| e.to_string())?;
                let mut zip = zip::ZipWriter::new(file);
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                let meta_json =
                    serde_json::to_string_pretty(&theme.metadata).map_err(|e| e.to_string())?;
                zip.start_file("theme.json", opts).map_err(|e| e.to_string())?;
                zip.write_all(meta_json.as_bytes()).map_err(|e| e.to_string())?;
                zip.start_file("theme.css", opts).map_err(|e| e.to_string())?;
                zip.write_all(theme.css.as_bytes()).map_err(|e| e.to_string())?;
                if let Some(prev) = &theme.preview_png {
                    if let Ok(bytes) = fs::read(prev) {
                        zip.start_file("preview.png", opts).map_err(|e| e.to_string())?;
                        zip.write_all(&bytes).map_err(|e| e.to_string())?;
                    }
                }
                zip.finish().map_err(|e| e.to_string())?;
                Ok(())
            }
            _ => theme.save_to(dest),
        }
    }

    pub fn on_theme_change<F>(&self, listener: F)
    where
        F: Fn(&ThemeSource) + Send + Sync + 'static,
    {
        self.listeners.lock().unwrap().push(Box::new(listener));
    }

    fn notify_listeners(&self, source: &ThemeSource) {
        let listeners = self.listeners.lock().unwrap();
        for listener in listeners.iter() {
            listener(source);
        }
    }

    pub fn reset_to_default(&self) -> ThemeApplicationResult {
        self.set_active_theme(ThemeSource::Default)
    }
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Global Singleton & Settings Synchronization
// ============================================================================

static THEME_MANAGER: OnceLock<Arc<ThemeManager>> = OnceLock::new();

pub fn theme_manager() -> Arc<ThemeManager> {
    THEME_MANAGER.get_or_init(|| Arc::new(ThemeManager::new())).clone()
}

pub fn init_theme_manager() -> Arc<ThemeManager> {
    theme_manager()
}

/// Apply theme, persist in `Settings` (when `cx` is available via `settings::update`), and refresh.
pub fn apply_theme(source: ThemeSource) -> ThemeApplicationResult {
    theme_manager().set_active_theme(source)
}

/// Apply theme and persist `active_theme_source` into `Settings`.
pub fn apply_and_persist(source: ThemeSource, cx: &mut gpui_kit::App) -> ThemeApplicationResult {
    let res = theme_manager().set_active_theme(source.clone());
    if res.success {
        let id = source.id();
        crate::settings::update(cx, move |s| s.active_theme_source = id);
    }
    res
}

/// Restore saved theme on startup / settings load (`Settings::apply_side_effects`).
pub fn sync_from_settings(active_theme_source: &str) {
    let target = ThemeSource::parse_id(active_theme_source);
    let mgr = theme_manager();
    if mgr.is_previewing() {
        return;
    }
    if mgr.active_theme() != target {
        let res = mgr.set_active_theme(target.clone());
        if !res.success && target != ThemeSource::Default {
            log::warn!("Could not restore theme '{}': {}", active_theme_source, res.message);
        }
    }
}

pub fn active_theme() -> ThemeSource {
    theme_manager().active_theme()
}

pub fn available_themes() -> Vec<ThemeSource> {
    theme_manager().available_themes()
}

pub fn builtin_themes() -> Vec<BuiltinTheme> {
    theme_manager().builtin_themes()
}

pub fn custom_themes() -> Vec<CustomTheme> {
    theme_manager().custom_themes()
}

pub fn create_custom_theme(
    metadata: CustomThemeMetadata,
    css: String,
) -> Result<CustomTheme, String> {
    theme_manager().create_custom_theme(metadata, css)
}

pub fn update_custom_theme(
    id: &str,
    metadata: Option<CustomThemeMetadata>,
    css: Option<String>,
) -> Result<CustomTheme, String> {
    theme_manager().update_custom_theme(id, metadata, css)
}

pub fn delete_custom_theme(id: &str) -> Result<(), String> {
    theme_manager().delete_custom_theme(id)
}

pub fn get_custom_theme(id: &str) -> Option<CustomTheme> {
    theme_manager().get_custom_theme(id)
}

pub fn duplicate_custom_theme(
    id: &str,
    new_id: Option<String>,
    new_name: Option<String>,
) -> Result<CustomTheme, String> {
    theme_manager().duplicate_custom_theme(id, new_id, new_name)
}

pub fn duplicate_builtin_to_custom(builtin: BuiltinTheme) -> Result<CustomTheme, String> {
    theme_manager().duplicate_builtin_to_custom(builtin)
}

pub fn import_theme(path: &Path) -> Result<CustomTheme, String> {
    theme_manager().import_theme(path)
}

pub fn export_theme(id: &str, dest: &Path) -> Result<(), String> {
    theme_manager().export_theme(id, dest)
}

pub fn preview_theme(source: ThemeSource) -> ThemeApplicationResult {
    theme_manager().preview_theme(source)
}

pub fn preview_live_css(css: &str) -> Result<(), String> {
    theme_manager().preview_live_css(css)
}

pub fn cancel_preview() -> ThemeApplicationResult {
    theme_manager().cancel_preview()
}

pub fn on_theme_change<F>(listener: F)
where
    F: Fn(&ThemeSource) + Send + Sync + 'static,
{
    theme_manager().on_theme_change(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vanta-tm-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crud_duplicate_and_package_roundtrip() {
        let dir = scratch_dir("crud");
        let mgr = ThemeManager::with_dir(dir.clone());
        let mut meta = CustomThemeMetadata::default();
        meta.name = "Amber Glass".to_string();
        meta.description = "Warm glass".to_string();
        let css = ":root { --vanta-accent: #FF7900; }\n.vanta-window { background: rgba(16,16,16,0.7); }".to_string();

        let created = mgr.create_custom_theme(meta, css.clone()).unwrap();
        assert_eq!(mgr.custom_themes().len(), 1);
        assert!(created.path.join("theme.json").is_file());
        assert!(created.path.join("theme.css").is_file());

        // Duplicate
        let dup = mgr.duplicate_custom_theme(&created.metadata.id, None, None).unwrap();
        assert_ne!(dup.metadata.id, created.metadata.id);
        assert_eq!(mgr.custom_themes().len(), 2);

        // Export .vantatheme zip package and re-import
        let pkg_path = dir.join("amber.vantatheme");
        mgr.export_theme(&created.metadata.id, &pkg_path).unwrap();
        assert!(pkg_path.is_file());
        let imported = mgr.import_theme(&pkg_path).unwrap();
        assert_eq!(imported.metadata.name, "Amber Glass");
        assert_eq!(mgr.custom_themes().len(), 3);

        // Export standalone .css and re-import
        let css_path = dir.join("standalone.css");
        mgr.export_theme(&created.metadata.id, &css_path).unwrap();
        let imported_css = mgr.import_theme(&css_path).unwrap();
        assert_eq!(imported_css.metadata.name, "standalone");

        // Delete
        mgr.delete_custom_theme(&imported_css.metadata.id).unwrap();
        assert_eq!(mgr.custom_themes().len(), 3);

        let _ = fs::remove_dir_all(&dir);
    }
}
