# Changelog

All notable changes to Soplos Terminal are documented in this file.

## [0.1.1] - 2026-12-17

### Fixed

- Send printable characters (including space and `AltGr` characters) directly on `keydown` in [keys.ts](src/lib/term/keys.ts) and remove `white-space: nowrap` from the hidden textarea in [view.ts](src/lib/term/view.ts), preventing WebKitGTK from turning spaces into non-breaking spaces (`U+00A0`) across X11 and Wayland desktops.
- Default `LANG`/`LC_ALL` to `C.UTF-8` when the session has `C`/`POSIX` or no locale set in [pty.rs](src-tauri/src/pty.rs), preventing `zsh` from miscounting multi-byte prompt symbols and jumping the cursor to the right edge.

## [0.1.0] - 2026-12-17

### Changed

- Own terminal emulator: xterm.js and its addons are gone. Escape sequences are interpreted in Rust (`src-tauri/src/vt`): screen, scrollback, alternate screen, scroll regions, insert/delete, tab stops, DEC line drawing, SGR with true color and the five underline styles, OSC 0/2/7/8, mouse modes 9/1000/1002/1003 with SGR, UTF-8 and urxvt encodings, bracketed paste, focus events, cursor shape (DECSCUSR), and answers to DA, DSR, DECRQM, DECRQSS, XTVERSION and the window size queries (CSI 14/16/18 t). After each read the page receives only the lines that changed.
- Own renderer for the screen, with WebGL2 or a 2D canvas. Box drawing, block elements and powerline separators are drawn as shapes that fill the cell.
- The page handles the keyboard (with input methods), the mouse, selection by character, word or line, paste, search and links itself.
- Images of the kitty graphics protocol are anchored to their line by the backend and removed with the screen they belong to.
- The automatic renderer no longer switches to the 2D canvas inside virtual machines (that change in 0.0.9 hid the cause instead of fixing it).

### Fixed

- Black boxes behind underlined text with the WebGL renderer, on virtual machines and on real hardware. The cause was in the WebGL renderer of xterm.js: underlined cells got a background rectangle filled with the opaque theme background.
- Typing after an autosuggestion of zsh appeared at the end of the line in tiling compositors such as Sway: the size of the window set by the compositor while the shell was starting never reached the shell, which kept the initial width.

### Known issues

- Lines do not reflow when the width of the window changes.

## [0.0.9] - 2026-12-16

### Fixed

- Black boxes behind recoloured text (zsh-syntax-highlighting) on virtual GPUs: in `auto` mode the 2D canvas renderer is now used inside a virtual machine instead of WebGL.
- Copy (Ctrl+Shift+C) goes through the webview clipboard first, with the native plugin as a fallback, for Wayland sessions where the native path lost the selection.
- Measure the character cell again once the fonts have loaded, to keep glyphs on the cell grid.

## [0.0.8] - 2026-12-15

### Fixed

- Apply inner terminal padding via `inset` rather than CSS padding on the FitAddon host so `FitAddon` measures the true available height and does not overflow the bottom edge when maximized.
- Clip the root window container with `overflow-hidden`.

## [0.0.7] - 2026-12-15

### Added

- Screenshots in README and AppStream metadata (`org.soplos.terminal.metainfo.xml`) across all 8 supported languages.
- `F1` shortcut and header button to open the About dialog.

## [0.0.6] - 2026-12-15

### Added

- Persistent configuration file at `~/.config/soplos-terminal/config` (`key = value` format) with automatic migration from previous browser storage, plus support for custom color schemes in `~/.config/soplos-terminal/themes/`.
- Built-in color schemes including the default **Soplos** palette, alongside Soplos Light, Soplos Classic, Dracula, Nord, Catppuccin Mocha and Tokyo Night.
- Categorized Settings modal (`Ctrl+,` or `--settings`) with Appearance, Font & Cursor, Terminal & Window (`columns`, `rows`, `padding`, `scrollback`, `confirmCloseRunning`), interactive Shortcuts editor (`keybind`) and Performance.
- System window theme detection (`dark`, `light`, `system`).
- Full interface translation into the 8 native Soplos languages (`en`, `es`, `fr`, `de`, `pt`, `it`, `ro`, `ru`) with a language selector.
- Clear screen action (`Ctrl+Shift+K` and context menu).
- Frontend unit tests (`npm test`).

### Fixed

- Dropping a file or script onto the terminal now focuses the window and terminal immediately so Enter can be pressed without clicking first.
- `-e` command parsing now respects single and double quotes instead of splitting blindly on whitespace.
- `copyOnSelect` waits for the selection to settle before copying and showing the clipboard toast.

## [0.0.5] - 2026-12-15

### Added

- Find in the output (`Ctrl+Shift+F`), with next and previous match.
- Right-click menu: copy, paste, select all and find. The middle button pastes the last selected text.
- Closing a tab, a pane or the window with a program running asks first.
- Double click a tab to rename it; `Ctrl+Shift+PageUp` / `PageDown` move it. `Ctrl+Shift+N` opens a new window (it was a second shortcut for a new tab).
- A command run with `-e` keeps its pane open when it ends ("Press Enter to close"), so the output can be read.

### Fixed

- Dragging a file onto the window types its path at the prompt (quoted, several files separated by spaces).
- After closing a tab, the one that comes back has the keyboard without having to click it.

## [0.0.4] - 2026-12-15

### Added

- A "Copied to clipboard" message appears over the terminal when text is copied, as in Ghostty.

### Fixed

- `Ctrl+Shift+A` selects up to the last line with text, not the empty rows below the prompt.

## [0.0.3] - 2026-12-14

Usable as the default terminal of the system.

### Added

- `soplos-terminal -e COMMAND` (also `-x`, `--execute`, `--command`) runs a command instead of the shell, as "Run in terminal" of the desktops expects.
- The package registers the terminal as `x-terminal-emulator` (low priority, it does not replace a choice already made) and as a terminal emulator for Xfce, so it can be picked as the default.

### Changed

- The Shell setting no longer shows a path: leave it empty to use yours (`zsh`, `bash`…) or type just `bash`, `zsh`, `fish`.

## [0.0.2] - 2026-12-14

Fixes from the first round of tests.

### Added

- `F11` toggles full screen and `Ctrl+Shift+A` selects all the text.
- The terminal opens in the folder given with `--working-directory DIR` (also `--cwd`, `-w` or a plain path), or in the folder it was launched from, so file managers can offer "Open terminal here".
- The settings show which shell is used when the field is empty.

### Changed

- The font size is in points, as in Ghostty and Xfce Terminal (default 11 pt, about 14.7 px). Before it was in pixels and looked smaller than in other terminals.
- Every launch opens its own window; the single-instance behaviour is gone.

### Fixed

- The keyboard goes back to the shell when the window regains focus or after a click.
- Removed an unused import warning.

## [0.0.1] - 2026-12-13

First test release of the Tauri version, for the development team. It replaces the Iced prototype and follows the look of the other Soplos 3.0 applications.

### Added

- Tabs, with an overview of all of them (live miniatures) opened from the title bar or with `Ctrl+Shift+O`. With a single tab the tab bar is hidden and the title is shown instead.
- Split panes, side by side or one over the other, with draggable dividers and keyboard navigation between them.
- Images with the kitty graphics protocol, the one Ghostty and kitty use: direct data, files, compressed data and data sent in chunks. They scroll with the text, are cleared with the screen and keep the original quality.
- A settings panel: theme, font and size, opacity, cursor, copy on select, shell and rendering.
- Automatic rendering: WebGL on computers with a GPU, a 2D canvas on computers without one. The speed test runs after the window is on the screen, and the rendering can also be chosen by hand.
- The terminal answers the size queries of programs (`CSI 14/16/18 t`), so `fastfetch` and similar tools can scale their images.
- Copy and paste, zoom, links that open with a click, and the window buttons of the 3.0 applications.
- A temporary `fastfetch` wrapper inside the shells of this terminal. In `type: auto`, fastfetch only draws its logo with the kitty protocol in a short list of terminals it knows by name, and shows character art everywhere else, so the wrapper asks for the kitty protocol. It does not touch the system or the user's configuration, and it goes away once fastfetch recognizes `soplos-terminal` (a patch for it is in `packaging/`).

### Changed

- On virtual machines, WebKitGTK's DMA-BUF renderer stays enabled in shared-memory mode, as in the other 3.0 applications, to avoid blank windows.
- Each icon is imported on its own, so the development server no longer sends the whole icon library (almost 9 MB) to the window.

### Fixed

- The package category was not valid for the Debian bundler.
