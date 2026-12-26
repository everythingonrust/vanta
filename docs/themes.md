# Vanta Theme & Custom CSS Ecosystem

Vanta separates **functionality (Rust)** from **presentation (Themes & CSS)**. You can switch between three built-in themes or craft completely custom visual identities using Vanta's native CSS styling engine—without restarting the application or modifying source code.

## Settings Locations

- **Settings → Appearance → Built-in Themes** (`builtin-themes`)
- **Settings → Appearance → Custom Themes** (`custom-themes`)

Both pages persist their selections in `Settings.active_theme_source` alongside accessibility and performance switches:

- `theme_glass_effects` (default `true`) — enables layered glass highlights, specular strips, and blur.
- `theme_reduced_motion` (default `false`) — disables or shortens theme and glass transition animations.

---

## Built-in Themes

Available immediately with zero downloads:

1. **macOS File Explorer (`macos`)**
   - Finder-inspired light and dark surfaces, traffic-light title bar accents, pill toolbar styling, translucent sidebar, and rounded geometry.
2. **More Liquid Glass (`liquid-glass`)**
   - Deeply translucent layered surfaces, refraction-inspired rims, specular highlight strips, and fluid reduced-motion-aware transitions.
3. **Black & White Full Glass (`black-white-glass`)**
   - Monochromatic full-glass theme: deep black translucent panels in dark mode, and highly transparent white glass with crisp white outlines and reflections in light mode.

Any built-in theme can be **Applied**, **Previewed** (with instant rollback), or **Cloned to Custom CSS** as a starting point for customization.

---

## Architecture

| Module | Responsibility |
|---|---|
| `crates/rf-app/src/theme_manager.rs` | Centralized singleton coordinating built-in/custom themes, live preview & rollback, `.css` / directory / `.vantatheme` zip import & export, and `Settings` persistence. |
| `crates/rf-app/src/theme_builtin.rs` | Built-in palettes, visual profiles (`BuiltinVisualProfile`), CSS variable exports, and glass surface decoration helpers. |
| `crates/rf-app/src/theme_custom.rs` | Theme metadata (`theme.json`), `CustomTheme`, ID validation/slugification, diagnostics, and package models. |
| `crates/rf-app/src/css_engine.rs` | Real CSS parser, validator, specificity/cascade resolver, `var(--name, fallback)` expander, `@keyframes` parser, formatter, and immutable `Arc<ResolvedThemeStyles>` snapshot applied to `Palette::for_window`. |
| `crates/rf-app/src/css_editor.rs` | Integrated CSS Theme Editor with line numbers, syntax highlighting, live validation diagnostics, CSS formatting, zoom controls, reference drawer, clipboard import/export, live mini-window preview, and Save / Apply / Reset / Cancel Preview controls. |

---

## Theme Package Format

Custom themes live under `<app_dir>/custom-themes/<id>/` and can be imported/exported as:

- Standalone `.css` file
- Theme directory
- `.vantatheme` (ZIP archive)

```text
VantaTheme/
├── theme.json
├── theme.css
└── preview.png   (optional, max 4 MiB)
```

Example `theme.json`:

```json
{
  "id": "midnight-glass",
  "name": "Midnight Glass",
  "description": "Deep obsidian translucent panels with warm amber accents.",
  "version": "1.0.0",
  "author": "Your Name",
  "vanta_version": ">=1.3.0",
  "tags": ["dark", "glass", "minimal"]
}
```

---

## CSS Variables & Selectors Reference

### Variables (`:root`)

| Variable | Description |
|---|---|
| `--vanta-background` | Main window background color |
| `--vanta-surface` | Sidebar, toolbar, and card surface color |
| `--vanta-accent` | Primary accent and active state color |
| `--vanta-text` | Primary foreground text color |
| `--vanta-text-secondary` | Muted labels and metadata text |
| `--vanta-border` | Subtle panel and control border color |
| `--vanta-glass-blur` | Backdrop blur radius (e.g. `24px`) |
| `--vanta-radius` | Global border radius (e.g. `12px`) |
| `--vanta-transition` | Transition duration (e.g. `200ms`) |

### Core Selectors

- `.vanta-window` — Root explorer window container
- `.vanta-titlebar` — Title bar and tab strip
- `.vanta-toolbar` — Navigation and command bar
- `.vanta-sidebar` — Left navigation sidebar
- `.vanta-file-item` — File and folder rows/cards
- `.vanta-button` / `.vanta-button:hover` — Buttons and hover state
- `.vanta-menu` — Context menus and popovers
- `.vanta-settings` / `.vanta-settings-card` — Settings view and cards

### Supported Pseudo-Classes

`:hover`, `:active`, `:focus`, `:selected`, `:disabled`, `:dark`, `:light`

---

## Supported vs Unsupported CSS Features

Because Vanta renders natively with **GPUI** (not a Chromium WebView), CSS is compiled into typed `ResolvedThemeStyles` snapshots for fast per-frame rendering.

- **Supported:** `:root` custom properties, `var(--name, fallback)`, comments, strings, selector specificity, pseudo-classes listed above, hex/rgb/rgba/hsl/hsla colors, linear gradients (sampled/blended for GPUI fills and highlights), px/rem lengths, borders, border-radius, padding/margin, gap, font size/weight/style, shadows, opacity, glass blur/opacity hints, and `@keyframes` opacity/translateY definitions.
- **Not supported:** Arbitrary DOM layout engines (CSS Grid/Flexbox arbitrary reflow), JavaScript execution, `@import`, external HTTP/filesystem `url(...)` resources, and browser-specific `expression()` or vendor filters.

---

## Security & Limits

Custom themes are treated as untrusted input:

- CSS is strictly **presentation-only** — it cannot execute JavaScript, Rust code, or shell commands.
- `javascript:`, `expression()`, `@import`, and external/filesystem `url(...)` references are rejected by validation.
- Theme IDs are strictly validated to prevent path traversal.
- Payload limits: max `512 KiB` CSS, max `1 MiB` uncompressed manifest/CSS entry in `.vantatheme` packages, max `4 MiB` `preview.png`.
- Variable expansion depth is capped (`16`) to prevent cyclic `var(--a)` loops.

---

## Example Custom Theme

```css
:root {
  --vanta-background: #08090c;
  --vanta-surface: rgba(20, 22, 28, 0.78);
  --vanta-accent: #ff7900;
  --vanta-text: #f5f7fa;
  --vanta-text-secondary: #9aa3b2;
  --vanta-border: rgba(255, 255, 255, 0.12);
  --vanta-glass-blur: 28px;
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

.vanta-file-item {
  border-radius: var(--vanta-radius);
}

.vanta-button:hover {
  background: rgba(255, 121, 0, 0.18);
  transition: var(--vanta-transition);
}
```
