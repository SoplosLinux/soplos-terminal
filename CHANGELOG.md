# Changelog

All notable changes to Soplos Terminal are documented in this file.

## [3.0.0] - 2026-12-19

First production release of the Tauri version, which replaces the Iced prototype and follows the look of the other Soplos 3.0 applications.

### Added

- Tabs, with an overview of all of them (live miniatures) opened from the title bar or with `Ctrl+Shift+O`. With a single tab the tab bar is hidden and the title is shown instead. Double click a tab to rename it; `Ctrl+Shift+PageUp` / `PageDown` move it; `Alt+1` to `Alt+9` go to a tab.
- Split panes, side by side or one over the other, with draggable dividers and keyboard navigation. A new pane starts in the folder of the active one.
- Its own terminal emulator, with no third-party engine: escape sequences are interpreted in Rust (`src-tauri/src/vt`) with screen, scrollback, alternate screen, scroll regions, tab stops, DEC line drawing, true color, the five underline styles, OSC 0/2/7/8 (titles, folder, hyperlinks), mouse modes 9/1000/1002/1003 with SGR, UTF-8 and urxvt encodings, bracketed paste, focus events, cursor shapes, and answers to DA, DSR, DECRQM, DECRQSS, XTVERSION and the window size queries. After each read the page receives only the lines that changed.
- Its own renderer, with WebGL2 or a 2D canvas, chosen automatically by a speed test or by hand. Box drawing, block elements and powerline separators are drawn to fill the cell, so lines join whatever the font.
- Images with the kitty graphics protocol, the one Ghostty and kitty use: direct data, files, compressed data and data sent in chunks. They scroll with the text, are cleared with the screen and keep the original quality (`fastfetch`, `kitten icat`, `timg`, `chafa`).
- A temporary `fastfetch` wrapper inside the shells of this terminal, because in `type: auto` fastfetch only draws its logo with the kitty protocol in terminals it knows by name. It does not touch the system or the user's configuration, and it goes away once fastfetch recognizes `soplos-terminal` (a patch for it is in `packaging/`).
- A categorized Settings window (`Ctrl+,` or `--settings`): appearance, font and cursor, terminal and window (columns, rows, padding, scrollback, shell, confirm on close), shortcuts and performance. The window theme can be dark, light or follow the system.
- Color schemes: the Soplos palette by default, Soplos Light, Soplos Classic, Dracula, Nord, Catppuccin Mocha and Tokyo Night, plus your own in `~/.config/soplos-terminal/themes/`.
- An interactive shortcuts editor. Every shortcut can be changed.
- A persistent configuration file, `~/.config/soplos-terminal/config`, in plain `key = value` format.
- The interface in the 8 languages of Soplos (`en`, `es`, `fr`, `de`, `pt`, `it`, `ro`, `ru`), with a selector.
- Find in the output (`Ctrl+Shift+F`), a right-click menu, pasting with the middle button, select all (`Ctrl+Shift+A`), clear screen (`Ctrl+Shift+K`), zoom, links that open with a click, and a "Copied to clipboard" message.
- Dragging files onto the window types their quoted paths at the prompt and gives the terminal the keyboard.
- `Ctrl+Shift+N` opens a new window; `F11` toggles full screen; `F1` opens About.
- Asks before closing a tab, a pane or the window while a program is running.
- Command line: `--working-directory DIR` (also `--workdir`, `--cwd`, `-w` or a plain path) opens in a folder, and `-e COMMAND` (also `-x`, `--execute`, `--command`, with quotes respected) runs a command and keeps the pane open when it ends.
- The package registers the terminal as `x-terminal-emulator` (low priority, it does not replace a choice already made) and as a terminal emulator for Xfce and Plasma, so it can be the default terminal for "Open terminal here" and "Run in terminal".
- The font size is in points, as in Ghostty and Xfce Terminal (default 11 pt), and every launch opens its own window.
- Window buttons and frame of the 3.0 applications, a translucent window with adjustable opacity, and frontend unit tests (`npm test`).

### Fixed

- Spaces and printable characters (including `AltGr`) are sent directly from the keyboard event, so WebKitGTK no longer turns spaces into non-breaking spaces under X11 and Wayland.
- `LANG` and `LC_ALL` default to `C.UTF-8` when the session has `C`, `POSIX` or nothing, so `zsh` counts multi-byte prompt symbols correctly.
- The size of the window set by a tiling compositor while the shell starts now reaches the shell.
- On virtual machines, WebKitGTK's DMA-BUF renderer stays enabled in shared-memory mode, as in the other 3.0 applications, to avoid blank windows.

### Known issues

- Lines do not reflow when the width of the window changes.
