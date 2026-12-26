<p align="center">
  <img alt="Vanta" src="banner.png" width="100%">
</p>

<p align="center">
  <img alt="Vanta preview" src="preview.png" width="100%">
</p>

<p align="center">
  <b>A file manager that never waits on the disk.</b><br>
  Tabs, dual panes, archives as folders, preview on <kbd>Space</kbd>.<br>
  Written in Rust. Windows · macOS · Linux.
</p>

<p align="center">
  <a href="https://github.com/everythingonrust/Vanta/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/everythingonrust/Vanta?label=Vanta&labelColor=1a1a1a&color=ff6a1a"></a>
  <img alt="Windows" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-1a1a1a?labelColor=1a1a1a">
  <img alt="macOS" src="https://img.shields.io/badge/macOS_26-Apple_Silicon_%7C_Intel-1a1a1a?labelColor=1a1a1a">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-x64_%7C_ARM64-1a1a1a?labelColor=1a1a1a">
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-1a1a1a?labelColor=1a1a1a"></a>
</p>

---

## Why Vanta

| | |
|---|---|
| **Instant** | Opens 100,000 files in ~100 ms. Background threads handle everything—listing, thumbnails, search, copies—so the UI never freezes. |
| **Powerful** | Native tabs, dual pane, ZIP/7z/RAR/tar/ISO as folders, bulk rename, folder sizes, treemap disk usage, Git status column, colour tags, quick search (<kbd>Alt</kbd>+<kbd>Space</kbd>). |
| **Yours** | No accounts, no telemetry, no network calls unless you enable them. MIT licensed. Updates install silently in the background. |

---

## Performance

Vanta was designed from the ground up for speed. Every disk, shell, and network operation runs on background threads—the interface thread only draws.

### Opening folders

| Folder | Vanta (background) | Vanta (cold start) | File Explorer | Files | Arke |
|---|---:|---:|---:|---:|---:|
| Empty | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms |
| 1,000 files | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms |
| 10,000 files | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms |
| 100,000 files | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms |

<p align="center">
  <img alt="Folder opening speed comparison" src="compare.png" width="100%">
</p>

<sub>Measured on Ryzen 7 9800X3D, 32 GB, NVMe SSD, Windows 11. "Background" = process already running. Vanta keeps its process alive by default (Settings › Advanced).</sub>

### Copying & deleting

| Operation | Vanta | File Explorer | robocopy /MT:16 | FastCopy | TeraCopy |
|---|---:|---:|---:|---:|---:|
| 10,000 small files (40 MB) | **1.0 s** | 17.0 s | **1.0 s** | 5.1 s | 5.3 s |
| 150 photos/clips (3.3 GB) | **0.70 s** | 1.32 s | 0.82 s | 0.98 s | 3.02 s |
| 20,000 files → Recycle Bin | **0.02 s** | 2.3 s | — | — | — |
| Extract 10,000-file ZIP | **3.2 s** | 26.2 s | — | — | — |

Vanta's copy engine handles name conflicts, pauses/resumes, byte-for-byte verification, and speed capping.

---

## Features

### Browsing
- **Tabs** — drag to reorder, pull out into new window, pin, name
- **Saved sessions** — restore windows with tabs, split panes, scroll positions
- **Dual pane** — horizontal or vertical, independent navigation
- **Views** — Details, Grid, List, Column, Photos (Ctrl+Shift+1…6)
- **Grouping & sorting** — multi-column sort (Shift-click), group by any column
- **Preview pane** — right or bottom, shows file info, images, text
- **Colour tags** — 7 colours, filter by tag
- **Shelf** — temporary holding area for files across folders
- **Network** — SMB, FTP, SFTP (servers open as tabs)
- **Cloud** — OneDrive, Proton, Dropbox, MEGA in sidebar

### Files
- **Undo/Redo** — renames, copies, moves, deletes, flattening
- **Bulk rename** — find/replace, numbering, regex, preview
- **Folder sizes** — on demand, cached across restarts, size-on-disk
- **Disk usage** — treemap + duplicate finder (same content → Recycle Bin)
- **Git status** — column showing modified/staged/untracked
- **Full Explorer context menu** — Send to, Open with, etc.
- **Drag & drop** — with Explorer, desktop, browsers, Outlook

### Archives
Open like folders: **ZIP, 7z, RAR, tar, ISO** (password-protected too).  
Edit inside: **ZIP, 7z, tar** (add, delete, rename).  
Create: **ZIP, 7z, tar.zst** on all cores.  
Powered by **rarchive** — 10× faster than UnRAR on RAR.

### Convert
Right-click → **Convert** — images, audio, video, documents, tables, archives.  
Middle-click a file for format ring; Shift-click for options (quality, bitrate).  
`vanta convert <files> --to <format>` from terminal.

### Search
- **Name index** — 3.6M files searched in 0.38 s (File Explorer: 1.8–32 s)
- **Quick search** (Alt+Space) — apps, files, bookmarks, Windows settings
- **Content search** — ripgrep-powered, 6 background threads

### Windows integration
- Default file manager (Win+E, folders, Recycle Bin)
- Other apps' Open/Save dialogs → Vanta (per-app start folder)
- Mica, dark mode, system accent
- GPU/CPU renderer switch (no flicker under load)

### Experimental (Windows)
- **HyperGlass** — frosted glass backdrop
- **Dock** — Start, pinned/running apps, tray, control centre, notifications
- **Desktop** — icons, wallpaper, rounded corners
- **Shell mode** — replace Explorer entirely (guard restores on crash)

### macOS (beta)
Same core, native AppKit + Liquid Glass. Tabs, dual pane, Quick Look (Space), archives, bulk rename, tags, Git status, Ferry.

### Themes & Custom CSS
Switch instantly between three built-in themes (**macOS File Explorer**, **More Liquid Glass**, **Black & White Full Glass**) or build custom themes with Vanta's native CSS engine and integrated editor (`Settings › Appearance › Built-in Themes` / `Custom Themes`). Supports live preview, syntax highlighting, validation, `.css` / `.vantatheme` import & export, glass effects, and reduced-motion preferences. See [Theme & CSS Developer Guide](docs/themes.md).

---

## DirectLook

Select a file, press <kbd>Space</kbd> — instant preview in a separate process.

| File type | Ready in |
|---|---|
| JPEG 3840×2160 | 24–86 ms |
| Syntax-highlighted code | 23–44 ms |
| 7z archive (contents) | 19–31 ms |
| MP3 (tags, lyrics) | 27–32 ms |
| H.264 1080p video | 146–185 ms (first frame) |

Compare two files: select both, press <kbd>Space</kbd>. Text selectable & copyable.  
Works in Explorer & on desktop too (Settings › DirectLook).

---

## Ferry

Send files to nearby devices (AirDrop-style): right-click → **Send with Ferry**.

- End-to-end encrypted (QUIC + TLS 1.3), direct device-to-device
- Pair by 6-digit code, no server, no account
- Resume on interruption, per-file verification
- Speed test built in
- macOS speaks the same protocol

---

## Add-ons (Settings › Add-ons)

| Add-on | Description |
|---|---|
| **HyperDownload** | Multi-connection downloader, torrents, magnet links, video preview before complete |
| **HyperTask** | Task manager (never hangs), can replace Windows Task Manager |
| **inalterm** | GPU terminal for Windows (experimental) |

Install one click, SHA-256 verified, removable anytime.

---

## Download

| Platform | Download |
|---|---|
| **Windows** (x64 / ARM64) | [`Vanta-win-Setup.exe`](https://github.com/everythingonrust/Vanta/releases/latest/download/Vanta-win-Setup.exe) · [Portable](https://github.com/everythingonrust/Vanta/releases/latest/download/Vanta-win-portable.zip) |
| **macOS** (Apple Silicon / Intel) | [`Vanta-mac.dmg`](https://github.com/everythingonrust/Vanta/releases/latest/download/Vanta-mac.dmg) |
| **Linux** (x64 / ARM64) | [`Vanta-linux.AppImage`](https://github.com/everythingonrust/Vanta/releases/latest/download/Vanta-linux.AppImage) · [`Vanta-linux-arm64.AppImage`](https://github.com/everythingonrust/Vanta/releases/latest/download/Vanta-linux-arm64.AppImage) |

> **Note:** Windows Defender may flag the installer as a false positive (unsigned). [Details](https://github.com/everythingonrust/Vanta/issues/1200).

---

## Install from Source

```bash
# Requirements: Rust 1.95+, Visual Studio Build Tools (Windows) / Xcode (macOS)
git clone https://github.com/everythingonrust/Vanta
cd Vanta
cargo build --release -p rf-app --bin Vanta
```

- **Windows**: `cargo run --release -p rf-app --bin Vanta`
- **macOS**: Build via `macos/` (see [macOS build guide](docs/build/macos.md))
- **Linux**: `cargo build --release -p rf-app --bin Vanta` (experimental)

---

## Built With

| Component | License |
|---|---|
| **GPUI** (Zed's UI framework) | Apache-2.0 |
| **gpui-kit** | Apache-2.0 |
| **windows-rs** | MIT / Apache-2.0 |
| **Velopack** (installer/updates) | MIT |
| **rarchive** (archive engine) | MIT / Apache-2.0 |
| **Lucide icons** | ISC |
| **zip, sevenz-rust2, tar, flate2, zstd** | MIT / Apache-2.0 |
| **notify** | CC0 / Artistic-2.0 |
| **chrono, serde, toml** | MIT / Apache-2.0 |

Fonts: **Bricolage Grotesque** (Atelier Triay), **Doto** (Google Fonts), **Inal Sans** (Cal Sans UI, SIL OFL 1.1)

---

## Links

- **Repository**: [github.com/everythingonrust/Vanta](https://github.com/everythingonrust/Vanta)
- **Issues**: [Report a bug / Request a feature](https://github.com/everythingonrust/Vanta/issues)
- **Releases**: [All versions + changelogs](https://github.com/everythingonrust/Vanta/releases)
- **Discord**: [Community](https://discord.gg/vanta)

---

## License

MIT — see [LICENSE](LICENSE).  
GPUI fork retains Zed's Apache-2.0 license in its own repository.

---

<p align="center">
  <sub>Made by <a href="https://github.com/everythingonrust">Everything On Rust</a></sub>
</p>