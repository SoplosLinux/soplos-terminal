# Soplos Terminal

![Version](https://img.shields.io/badge/version-0.0.6-blue)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-green)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey)
![Tauri](https://img.shields.io/badge/Tauri-2-orange)
![Rust](https://img.shields.io/badge/Rust-1.80+-orange)
![Svelte](https://img.shields.io/badge/Svelte-4-red)

Terminal emulator for Soplos Linux.

Tabs, split panes, an overview of all tabs, customizable color schemes, keybindings and images in the kitty graphics protocol, with the same look as the other Soplos 3.0 applications.

## Features

- **Tabs and an overview.** Open it with the grid button or `Ctrl+Shift+O`: every tab is shown as a live miniature. Double click a tab to rename it; `Ctrl+Shift+PgUp`/`PgDn` reorder it. With a single tab the tab bar is hidden.
- **Split panes.** Side by side or one over the other, with draggable dividers. A new pane starts in the directory of the one it came from.
- **Images.** The kitty graphics protocol is supported: `fastfetch`, `kitten icat`, `timg`, `chafa` and others draw their images at full quality, scrolling with the text.
- **Rendering by the computer.** WebGL where there is a GPU, a 2D canvas where there is not. The choice is automatic and can be changed in the settings.
- **Settings & Configuration.** Categorized settings modal (`Ctrl+,`) for window theme (`dark`, `light`, `system`), language (8 native Soplos languages), color schemes (with the Soplos palette by default), font and size, opacity, padding, cursor, initial `columns × rows`, scrollback, copy on select, confirm on close, custom shortcuts, and shell.
- **Find, context menu & drag-and-drop.** Search in output (`Ctrl+Shift+F`), right-click menu, middle-click primary paste, and dragging files onto the window inserts their quoted paths and keeps keyboard focus.

## Shortcuts

All shortcuts can be customized in **Settings → Shortcuts**.

| Keys | Action |
|---|---|
| `Ctrl+Shift+T` | New tab |
| `Ctrl+Shift+W` | Close the pane (the tab, if it is the last one) |
| `Ctrl+Shift+N` | New window |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split to the right / down |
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
| `F1` | About Soplos Terminal |
| `Ctrl+,` | Open settings |

## Configuration & CLI

Settings are saved automatically to `~/.config/soplos-terminal/config` (plain `key = value` format). Custom color schemes can be placed in `~/.config/soplos-terminal/themes/`.

Supported command-line options:

- `--working-directory DIR` (also `--workdir`, `--cwd`, `-w`, or a bare directory path): open in the specified folder.
- `-e COMMAND` (also `-x`, `--execute`, `--command`): run a command instead of the shell and keep the pane open when it finishes.
- `--settings`: open the window with the Settings modal open.

## Architecture

The terminal widget is [xterm.js](https://xtermjs.org) in a Tauri 2 window, with a Svelte 4 and Tailwind CSS frontend rendered through the system's WebKitGTK. The Rust backend opens the pseudo-terminal, starts the shell and filters its output: the graphics commands of the kitty protocol are taken out, decoded and sent to the page next to the text, in order, so an image is drawn where the cursor was.

```
src/                     Frontend (Svelte)
  components/            Terminal, categorized settings modal, window buttons
  lib/                   Panes, kitty graphics, GPU test, settings, themes, keybinds, i18n
src-tauri/src/
  config.rs              Persistent config (~/.config/soplos-terminal/config) and themes
  pty.rs                 Pseudo-terminal and shell
  kitty.rs               Kitty graphics protocol (with tests)
  shims.rs               Temporary fastfetch wrapper
tests/                   Frontend unit tests
packaging/               Patch for fastfetch
```

## fastfetch

In `type: auto`, fastfetch only uses the kitty graphics protocol when the name of the terminal is in a short list (kitty, ghostty, konsole, wezterm, wayst, warp); in any other it draws character art. Until it knows `soplos-terminal`, the shells of this terminal have a small wrapper that asks for the protocol, so a plain `fastfetch` shows the logo at full quality. It does not touch the system or the configuration. A patch for fastfetch that makes the wrapper unnecessary is in [`packaging/`](packaging/fastfetch-recognize-soplos-terminal.patch).

## Development

```bash
npm install
npm test               # frontend unit tests
npm run tauri dev      # development window
npm run tauri build    # Debian package in src-tauri/target/release/bundle/deb
```

Every launch opens its own independent window.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
