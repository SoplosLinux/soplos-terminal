# Soplos Terminal

![Version](https://img.shields.io/badge/version-0.1.0-blue)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-green)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey)
![Tauri](https://img.shields.io/badge/Tauri-2-orange)
![Rust](https://img.shields.io/badge/Rust-1.80+-orange)
![Svelte](https://img.shields.io/badge/Svelte-4-red)

Terminal emulator for Soplos Linux.

Tabs, split panes, an overview of all tabs, customizable color schemes, keybindings and images in the kitty graphics protocol, built with Tauri 2: a Rust backend and a Svelte 4 + Tailwind CSS frontend, rendered through the system's WebKitGTK. The terminal emulator is its own: escape sequences are interpreted in Rust and the screen is drawn by its own WebGL and 2D canvas renderer, with no third-party terminal engine.

## Screenshots

| ![Terminal](src-tauri/resources/screenshots/screenshot01.png) Clean translucent window with Soplos colors | ![Kitty Graphics](src-tauri/resources/screenshots/screenshot02.png) Crisp image rendering with the kitty graphics protocol | ![Split Panes](src-tauri/resources/screenshots/screenshot03.png) Horizontal and vertical split panes with draggable dividers |
|:---:|:---:|:---:|
| ![Tab Overview](src-tauri/resources/screenshots/screenshot04.png) Live tab overview with htop and btop in Soplos colors | ![Appearance](src-tauri/resources/screenshots/screenshot05.png) Appearance settings with theme, language and color scheme preview | ![Font & Cursor](src-tauri/resources/screenshots/screenshot06.png) Font family presets, point size and cursor style |
| ![Terminal & Window](src-tauri/resources/screenshots/screenshot07.png) Shell, scrollback, initial columns/rows and close confirmation | ![Shortcuts](src-tauri/resources/screenshots/screenshot08.png) Interactive keyboard shortcuts editor | ![Performance](src-tauri/resources/screenshots/screenshot09.png) Automatic WebGL/Canvas renderer and config file path |

## Installation

Soplos Terminal comes preinstalled on Soplos Linux. If you need to install it manually:

```bash
sudo apt install soplos-terminal
```

## Features

- **Tabs and overview**: open it with the grid button or `Ctrl+Shift+O` to see every tab as a live miniature. Double click a tab to rename it; `Ctrl+Shift+PgUp`/`PgDn` reorder it. With a single tab the tab bar is hidden.
- **Split panes**: side by side or one over the other, with draggable dividers. A new pane starts in the working directory of the active one.
- **Images**: full support for the kitty graphics protocol (`fastfetch`, `kitten icat`, `timg`, `chafa`), scrolling with the text.
- **Own terminal engine**: VT parser, screen, scrollback and alternate screen written in Rust; mouse reporting, bracketed paste, OSC 8 hyperlinks, true color and the five underline styles.
- **Automatic rendering**: WebGL where a GPU is available, 2D canvas where it is not, with a runtime benchmark and manual override. Box drawing, block elements and powerline separators are drawn to fill the cell, so lines join whatever the font.
- **Settings & Configuration**: categorized settings modal (`Ctrl+,` or `F1` for About) for window theme (`dark`, `light`, `system`), language, color schemes (with the Soplos palette by default), font and size, opacity, padding, cursor, initial `columns × rows`, scrollback, copy on select, confirm on close, custom shortcuts, and shell.
- **Find, context menu & drag-and-drop**: search in output (`Ctrl+Shift+F`), right-click menu, middle-click primary paste, and dragging files onto the window inserts their quoted paths and keeps keyboard focus.

## Keyboard shortcuts

All shortcuts can be customized in **Settings → Shortcuts**.

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+T` | New tab |
| `Ctrl+Shift+W` | Close the pane (or tab, if it is the last one) |
| `Ctrl+Shift+N` | New window |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split right / down |
| `Ctrl+Shift+←↑↓→` | Move between panes |
| `Ctrl+Shift+O` | Show all tabs |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+Shift+PgUp` / `PgDn` | Move tab left / right |
| `Alt+1` … `Alt+9` | Go to a tab |
| `Ctrl+Shift+F` | Find in output |
| `Ctrl+Shift+A` | Select all |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste |
| `Ctrl+Shift+K` | Clear screen |
| `Ctrl` `+` / `-` / `0` | Zoom in / out / reset |
| `F11` | Toggle full screen |
| `F1` | Open About dialog |
| `Ctrl+,` | Open settings |

## Configuration & CLI

Settings are saved automatically to `~/.config/soplos-terminal/config` (plain `key = value` format). Custom color schemes can be placed in `~/.config/soplos-terminal/themes/`.

Supported command-line options:

- `--working-directory DIR` (also `--workdir`, `--cwd`, `-w`, or a bare directory path): open in the specified folder.
- `-e COMMAND` (also `-x`, `--execute`, `--command`): run a command instead of the shell and keep the pane open when it finishes.
- `--settings`: open the window with the Settings modal open.

## Languages

The interface is available in 8 languages: English, Español, Deutsch, Français, Italiano, Português, Română and Русский. It starts in the system language and falls back to English. The language can be changed at any time from **Settings → Appearance**.

## Architecture

- **Frontend** (`src/`): Svelte 4 components (`Terminal`, categorized `SettingsPanel`, `AboutDialog`, `WindowControls`) and TypeScript modules: the terminal view (`term/view`, `term/screen`, `term/keys`), the renderer (`renderer`), and `panes`, `gpu`, `settings`, `themes`, `keybinds`, `i18n`.
- **Backend** (`src-tauri/src/`): Rust modules for the terminal emulator (`vt/`), the bridge between the shell and the page (`engine.rs`), configuration (`config.rs`), pseudo-terminal (`pty.rs`), kitty graphics protocol (`kitty.rs`), WebKitGTK/IME fixes (`env.rs`), and the temporary `fastfetch` wrapper (`shims.rs`).
- **Tests** (`tests/` & `src-tauri/`): Rust unit tests and frontend TypeScript unit tests.

## Building

```bash
npm install
npm test               # frontend unit tests
npm run tauri dev      # development
npm run tauri build    # Debian package in src-tauri/target/release/bundle/deb
```

## License

Copyright © 2026 Sergi Perich <info@soploslinux.com>. Published under the GPL-3.0-or-later license. See `LICENSE`.
