//! The terminal emulator of Soplos Terminal: the screen, the scrollback and every escape
//! sequence a program uses, in its own code. The page gets the lines that changed after each
//! read of the pty (see [`Emulator::take_update`]) and only draws them.

mod parser;
pub mod width;

use std::collections::VecDeque;

pub use parser::{Handler, Params, Parser};

// ---------------------------------------------------------------------------------------------
// Cells and lines.

/// Colours: 0 is the default colour, `PALETTE | index` one of the 256 palette colours and
/// `RGB | 0xRRGGBB` a direct colour.
pub const PALETTE: u32 = 0x0100_0000;
pub const RGB: u32 = 0x0200_0000;

pub const BOLD: u16 = 1 << 0;
pub const DIM: u16 = 1 << 1;
pub const ITALIC: u16 = 1 << 2;
/// Underline style (0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed) in bits 3..6.
pub const UNDERLINE_SHIFT: u16 = 3;
pub const UNDERLINE_MASK: u16 = 0b111 << UNDERLINE_SHIFT;
pub const BLINK: u16 = 1 << 6;
pub const INVERSE: u16 = 1 << 7;
pub const INVISIBLE: u16 = 1 << 8;
pub const STRIKE: u16 = 1 << 9;
pub const OVERLINE: u16 = 1 << 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Attr {
    pub fg: u32,
    pub bg: u32,
    pub flags: u16,
    /// Underline colour; 0 follows the text.
    pub ul: u32,
    /// Hyperlink (OSC 8) id; 0 for none.
    pub link: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    pub ch: char,
    /// 1, 2 for the first half of a wide character, 0 for its second half.
    pub width: u8,
    pub attr: Attr,
}

impl Cell {
    fn blank(bg: u32) -> Cell {
        Cell { ch: ' ', width: 1, attr: Attr { bg, ..Attr::default() } }
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub cells: Vec<Cell>,
    /// Combining marks joined to a cell, by column (rare, so kept apart).
    pub marks: Vec<(u16, String)>,
    /// The text goes on in the next line (it was wrapped, not ended).
    pub wrapped: bool,
    dirty: bool,
}

impl Line {
    fn new(cols: usize, bg: u32) -> Line {
        Line { cells: vec![Cell::blank(bg); cols], marks: Vec::new(), wrapped: false, dirty: true }
    }

    fn resize(&mut self, cols: usize) {
        self.cells.resize(cols, Cell::blank(0));
        self.marks.retain(|(x, _)| (*x as usize) < cols);
        // A wide character cut in half at the edge becomes a blank.
        if let Some(last) = self.cells.last_mut() {
            if last.width == 2 {
                *last = Cell::blank(last.attr.bg);
            }
        }
        self.dirty = true;
    }

    fn clear_mark(&mut self, x: usize) {
        if !self.marks.is_empty() {
            self.marks.retain(|(c, _)| *c as usize != x);
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (x, c) in self.cells.iter().enumerate() {
            if c.width == 0 {
                continue;
            }
            s.push(c.ch);
            if let Some((_, m)) = self.marks.iter().find(|(mx, _)| *mx as usize == x) {
                s.push_str(m);
            }
        }
        s
    }
}

struct Buffer {
    /// Scrollback followed by the screen: the screen is the last `rows` lines.
    lines: VecDeque<Line>,
    max_scrollback: usize,
    saved: Option<Saved>,
    /// Lowest line changed since the last update.
    dirty_from: usize,
    /// Lines dropped from the top since the last update.
    trimmed: usize,
}

impl Buffer {
    fn new(cols: usize, rows: usize, max_scrollback: usize) -> Buffer {
        Buffer {
            lines: (0..rows).map(|_| Line::new(cols, 0)).collect(),
            max_scrollback,
            saved: None,
            dirty_from: 0,
            trimmed: 0,
        }
    }

    fn base(&self, rows: usize) -> usize {
        self.lines.len() - rows
    }

    fn touch(&mut self, index: usize) {
        if let Some(l) = self.lines.get_mut(index) {
            l.dirty = true;
        }
        self.dirty_from = self.dirty_from.min(index);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Charset {
    Ascii,
    /// DEC special graphics: the line drawing set.
    Graphics,
}

#[derive(Clone, Copy, Debug)]
struct Saved {
    x: usize,
    y: usize,
    attr: Attr,
    origin: bool,
    charsets: [Charset; 4],
    gl: usize,
    pending_wrap: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mouse {
    #[default]
    Off = 0,
    /// X10 compatibility: presses only.
    Press = 1,
    /// Presses and releases.
    Normal = 2,
    /// And motion while a button is held.
    Button = 3,
    /// And any motion.
    Any = 4,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum MouseEncoding {
    #[default]
    Default = 0,
    Sgr = 1,
    Utf8 = 2,
    Urxvt = 3,
}

#[derive(Clone, Copy, Debug)]
struct Modes {
    insert: bool,
    wrap: bool,
    origin: bool,
    app_cursor: bool,
    app_keypad: bool,
    cursor_visible: bool,
    mouse: Mouse,
    mouse_encoding: MouseEncoding,
    focus: bool,
    bracketed_paste: bool,
    reverse: bool,
    newline: bool,
    alt_scroll: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Modes {
            insert: false,
            wrap: true,
            origin: false,
            app_cursor: false,
            app_keypad: false,
            cursor_visible: true,
            mouse: Mouse::Off,
            mouse_encoding: MouseEncoding::Default,
            focus: false,
            bracketed_paste: false,
            reverse: false,
            newline: false,
            alt_scroll: true,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The terminal.

pub struct Term {
    cols: usize,
    rows: usize,
    normal: Buffer,
    alt: Buffer,
    alt_active: bool,
    switched: bool,
    x: usize,
    y: usize,
    pending_wrap: bool,
    attr: Attr,
    charsets: [Charset; 4],
    gl: usize,
    top: usize,
    bottom: usize,
    tabs: Vec<bool>,
    modes: Modes,
    cursor_style: u8,
    title: String,
    title_changed: bool,
    cwd: Option<String>,
    bell: bool,
    last_char: Option<char>,
    links: Vec<String>,
    new_links: Vec<u32>,
    /// Size of a cell in pixels, for programs that ask (CSI 14/16 t) and for images.
    cell_px: (u32, u32),
    /// Answers for the program, to be written to the pty.
    replies: Vec<u8>,
    /// The screen was cleared: its images go with it. `Some(true)` for the alternate screen.
    images_cleared: Option<bool>,
    pub version: String,
}

impl Term {
    pub fn new(cols: usize, rows: usize, max_scrollback: usize) -> Term {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Term {
            cols,
            rows,
            normal: Buffer::new(cols, rows, max_scrollback),
            alt: Buffer::new(cols, rows, 0),
            alt_active: false,
            switched: false,
            x: 0,
            y: 0,
            pending_wrap: false,
            attr: Attr::default(),
            charsets: [Charset::Ascii; 4],
            gl: 0,
            top: 0,
            bottom: rows - 1,
            tabs: (0..cols).map(|x| x % 8 == 0).collect(),
            modes: Modes::default(),
            cursor_style: 0,
            title: String::new(),
            title_changed: false,
            cwd: None,
            bell: false,
            last_char: None,
            links: Vec::new(),
            new_links: Vec::new(),
            cell_px: (8, 16),
            replies: Vec::new(),
            images_cleared: None,
            version: String::new(),
        }
    }

    /// Whether a screen was cleared since the last call, and which one (true: alternate).
    pub fn take_images_cleared(&mut self) -> Option<bool> {
        self.images_cleared.take()
    }

    fn buf(&mut self) -> &mut Buffer {
        if self.alt_active {
            &mut self.alt
        } else {
            &mut self.normal
        }
    }

    fn buf_ref(&self) -> &Buffer {
        if self.alt_active {
            &self.alt
        } else {
            &self.normal
        }
    }

    fn abs(&self, y: usize) -> usize {
        self.buf_ref().base(self.rows) + y
    }

    fn line(&mut self, y: usize) -> &mut Line {
        let index = self.abs(y);
        let buf = self.buf();
        buf.touch(index);
        &mut buf.lines[index]
    }

    #[allow(dead_code)]
    pub fn cols(&self) -> usize {
        self.cols
    }

    #[cfg(test)]
    pub fn rows(&self) -> usize {
        self.rows
    }

    #[cfg(test)]
    pub fn cursor(&self) -> (usize, usize) {
        (self.x, self.y)
    }

    pub fn is_alt(&self) -> bool {
        self.alt_active
    }

    #[cfg(test)]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[allow(dead_code)]
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The text of screen row `y`, for tests and for the title of a held pane.
    #[cfg(test)]
    pub fn row_text(&self, y: usize) -> String {
        let b = self.buf_ref();
        b.lines[b.base(self.rows) + y].text()
    }

    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    pub fn set_cell_pixels(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.cell_px = (w, h);
        }
    }

    pub fn cell_pixels(&self) -> (u32, u32) {
        self.cell_px
    }

    /// Where an image goes: the absolute line and column of the cursor, and which screen.
    pub fn anchor(&self) -> (usize, usize, bool) {
        (self.abs(self.y), self.x, self.alt_active)
    }

    /// Clear the screen and the scrollback but keep the line of the cursor (the prompt) at the
    /// top, as the "clear" action of a terminal does.
    pub fn clear_keeping_prompt(&mut self) {
        if self.alt_active {
            return;
        }
        let rows = self.rows;
        let cursor = self.abs(self.y);
        let mut prompt = self.normal.lines[cursor].clone();
        prompt.dirty = true;
        let dropped = self.normal.lines.len();
        self.normal.lines = std::iter::once(prompt).chain((1..rows).map(|_| Line::new(self.cols, 0))).collect();
        self.normal.trimmed += dropped;
        self.normal.dirty_from = 0;
        self.y = 0;
        self.images_cleared = Some(false);
    }

    fn reply(&mut self, s: &str) {
        self.replies.extend_from_slice(s.as_bytes());
    }

    // --- Resizing --------------------------------------------------------------------------

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        let old_rows = self.rows;
        for alt in [false, true] {
            let cursor_abs = if alt == self.alt_active { Some(self.abs(self.y)) } else { None };
            let buf = if alt { &mut self.alt } else { &mut self.normal };
            for line in buf.lines.iter_mut() {
                if line.cells.len() != cols {
                    line.resize(cols);
                }
            }
            if alt {
                // The alternate screen has no scrollback: it is exactly the screen.
                while buf.lines.len() > rows {
                    buf.lines.pop_front();
                }
                while buf.lines.len() < rows {
                    buf.lines.push_back(Line::new(cols, 0));
                }
            } else {
                // The screen is the last rows of the buffer. Growing shows lines of the
                // scrollback again; shrinking keeps the cursor row on the screen.
                while buf.lines.len() < rows {
                    buf.lines.push_back(Line::new(cols, 0));
                }
                if rows < old_rows {
                    if let Some(abs) = cursor_abs {
                        // Blank lines below the cursor are dropped rather than pushed up.
                        let mut extra = old_rows - rows;
                        while extra > 0 && buf.lines.len() > abs + 1 && buf.lines.len() > rows {
                            let last = buf.lines.back().unwrap();
                            if last.cells.iter().all(|c| c.ch == ' ' && c.attr == Attr::default()) {
                                buf.lines.pop_back();
                                extra -= 1;
                            } else {
                                break;
                            }
                        }
                    }
                }
            }
            let len = buf.lines.len();
            buf.dirty_from = len.saturating_sub(rows).min(buf.dirty_from);
            for line in buf.lines.iter_mut().skip(len.saturating_sub(rows)) {
                line.dirty = true;
            }
            if let Some(abs) = cursor_abs {
                let base = buf.lines.len() - rows;
                self.y = abs.saturating_sub(base).min(rows - 1);
            }
        }
        // The saved cursor of each buffer stays on the screen.
        for buf in [&mut self.normal, &mut self.alt] {
            if let Some(s) = buf.saved.as_mut() {
                s.x = s.x.min(cols - 1);
                s.y = s.y.min(rows - 1);
            }
        }
        self.cols = cols;
        self.rows = rows;
        self.x = self.x.min(cols - 1);
        self.pending_wrap = false;
        self.top = 0;
        self.bottom = rows - 1;
        self.tabs = (0..cols).map(|x| x % 8 == 0).collect();
        self.trim_scrollback();
    }

    fn trim_scrollback(&mut self) {
        let rows = self.rows;
        let buf = &mut self.normal;
        let max = buf.max_scrollback + rows;
        while buf.lines.len() > max {
            buf.lines.pop_front();
            buf.trimmed += 1;
            buf.dirty_from = buf.dirty_from.saturating_sub(1);
        }
    }

    // --- Scrolling -------------------------------------------------------------------------

    fn blank_line(&self) -> Line {
        Line::new(self.cols, self.attr.bg)
    }

    /// Move the lines of the scroll region up by `n`; new blank lines come in at the bottom.
    fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.bottom - self.top + 1);
        let full = self.top == 0 && self.bottom == self.rows - 1;
        if full && !self.alt_active {
            // The lines that leave the screen go to the scrollback.
            for _ in 0..n {
                let line = self.blank_line();
                self.normal.lines.push_back(line);
                let index = self.normal.lines.len() - 1;
                self.normal.touch(index);
            }
            self.trim_scrollback();
            return;
        }
        let top = self.abs(self.top);
        let bottom = self.abs(self.bottom);
        let blank = self.blank_line();
        let buf = self.buf();
        for _ in 0..n {
            buf.lines.remove(top);
            buf.lines.insert(bottom, blank.clone());
        }
        for i in top..=bottom {
            buf.touch(i);
        }
    }

    /// Move the lines of the scroll region down by `n`; blank lines come in at the top.
    fn scroll_down(&mut self, n: usize) {
        let n = n.min(self.bottom - self.top + 1);
        let top = self.abs(self.top);
        let bottom = self.abs(self.bottom);
        let blank = self.blank_line();
        let buf = self.buf();
        for _ in 0..n {
            buf.lines.remove(bottom);
            buf.lines.insert(top, blank.clone());
        }
        for i in top..=bottom {
            buf.touch(i);
        }
    }

    fn linefeed(&mut self) {
        self.pending_wrap = false;
        if self.y == self.bottom {
            self.scroll_up(1);
        } else if self.y < self.rows - 1 {
            self.y += 1;
        }
    }

    fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.y == self.top {
            self.scroll_down(1);
        } else if self.y > 0 {
            self.y -= 1;
        }
    }

    // --- Writing ---------------------------------------------------------------------------

    fn map_charset(&self, c: char) -> char {
        if self.charsets[self.gl] != Charset::Graphics {
            return c;
        }
        // DEC special graphics, as in VT100.
        match c {
            '`' => '◆', 'a' => '▒', 'b' => '␉', 'c' => '␌', 'd' => '␍', 'e' => '␊', 'f' => '°',
            'g' => '±', 'h' => '␤', 'i' => '␋', 'j' => '┘', 'k' => '┐', 'l' => '┌', 'm' => '└',
            'n' => '┼', 'o' => '⎺', 'p' => '⎻', 'q' => '─', 'r' => '⎼', 's' => '⎽', 't' => '├',
            'u' => '┤', 'v' => '┴', 'w' => '┬', 'x' => '│', 'y' => '≤', 'z' => '≥', '{' => 'π',
            '|' => '≠', '}' => '£', '~' => '·',
            _ => c,
        }
    }

    /// Clear the cell at `x` and the other half of a wide character it belongs to.
    fn clear_wide(&mut self, y: usize, x: usize) {
        let cols = self.cols;
        let bg = self.attr.bg;
        let line = self.line(y);
        let cell = line.cells[x];
        if cell.width == 0 && x > 0 {
            line.cells[x - 1] = Cell::blank(bg);
            line.clear_mark(x - 1);
        } else if cell.width == 2 && x + 1 < cols {
            line.cells[x + 1] = Cell::blank(bg);
        }
    }

    fn print_char(&mut self, c: char) {
        let c = self.map_charset(c);
        let w = width::of(c) as usize;
        if w == 0 {
            self.combine(c);
            return;
        }
        if self.pending_wrap && self.modes.wrap {
            let y = self.y;
            self.line(y).wrapped = true;
            self.linefeed();
            self.x = 0;
        }
        self.pending_wrap = false;
        if w == 2 && self.x == self.cols - 1 {
            if self.cols < 2 {
                return;
            }
            // A wide character does not fit at the edge: it goes to the next line.
            if self.modes.wrap {
                let (x, y, bg) = (self.x, self.y, self.attr.bg);
                self.clear_wide(y, x);
                let line = self.line(y);
                line.cells[x] = Cell::blank(bg);
                line.wrapped = true;
                self.linefeed();
                self.x = 0;
            } else {
                return;
            }
        }
        let (x, y, attr) = (self.x, self.y, self.attr);
        if self.modes.insert {
            let cols = self.cols;
            let line = self.line(y);
            for _ in 0..w {
                line.cells.insert(x, Cell::blank(attr.bg));
                line.cells.truncate(cols);
            }
            line.marks.clear();
        }
        self.clear_wide(y, x);
        if w == 2 {
            self.clear_wide(y, x + 1);
        }
        let line = self.line(y);
        line.cells[x] = Cell { ch: c, width: w as u8, attr };
        line.clear_mark(x);
        if w == 2 {
            line.cells[x + 1] = Cell { ch: ' ', width: 0, attr };
            line.clear_mark(x + 1);
        }
        self.last_char = Some(c);
        if x + w >= self.cols {
            self.x = self.cols - 1;
            self.pending_wrap = true;
        } else {
            self.x = x + w;
        }
    }

    /// A combining mark joins the character before the cursor.
    fn combine(&mut self, c: char) {
        let (y, cols) = (self.y, self.cols);
        let mut x = if self.pending_wrap { self.x } else if self.x > 0 { self.x - 1 } else { return };
        let line = self.line(y);
        if line.cells[x].width == 0 && x > 0 {
            x -= 1;
        }
        if x >= cols {
            return;
        }
        match line.marks.iter_mut().find(|(mx, _)| *mx as usize == x) {
            Some((_, s)) => {
                if s.len() < 32 {
                    s.push(c)
                }
            }
            None => line.marks.push((x as u16, c.to_string())),
        }
    }

    fn erase_cells(&mut self, y: usize, from: usize, to: usize) {
        let to = to.min(self.cols);
        if from >= to {
            return;
        }
        if from > 0 {
            self.clear_wide(y, from);
        }
        if to < self.cols {
            self.clear_wide(y, to - 1);
        }
        let bg = self.attr.bg;
        let line = self.line(y);
        for x in from..to {
            line.cells[x] = Cell::blank(bg);
        }
        line.marks.retain(|(x, _)| (*x as usize) < from || (*x as usize) >= to);
    }

    fn erase_line(&mut self, y: usize) {
        let cols = self.cols;
        self.erase_cells(y, 0, cols);
        self.line(y).wrapped = false;
    }

    // --- Cursor ----------------------------------------------------------------------------

    fn goto(&mut self, x: usize, y: usize) {
        self.pending_wrap = false;
        let (min_y, max_y) = if self.modes.origin { (self.top, self.bottom) } else { (0, self.rows - 1) };
        self.x = x.min(self.cols - 1);
        self.y = (y + if self.modes.origin { self.top } else { 0 }).clamp(min_y, max_y);
    }

    fn save_cursor(&mut self) {
        let saved = Saved {
            x: self.x,
            y: self.y,
            attr: self.attr,
            origin: self.modes.origin,
            charsets: self.charsets,
            gl: self.gl,
            pending_wrap: self.pending_wrap,
        };
        self.buf().saved = Some(saved);
    }

    fn restore_cursor(&mut self) {
        match self.buf().saved {
            Some(s) => {
                self.x = s.x.min(self.cols - 1);
                self.y = s.y.min(self.rows - 1);
                self.attr = s.attr;
                self.modes.origin = s.origin;
                self.charsets = s.charsets;
                self.gl = s.gl;
                self.pending_wrap = s.pending_wrap;
            }
            None => {
                self.x = 0;
                self.y = 0;
                self.attr = Attr::default();
                self.modes.origin = false;
                self.pending_wrap = false;
            }
        }
    }

    fn tab(&mut self, n: usize) {
        for _ in 0..n {
            let mut x = self.x + 1;
            while x < self.cols - 1 && !self.tabs[x] {
                x += 1;
            }
            self.x = x.min(self.cols - 1);
        }
        self.pending_wrap = false;
    }

    fn back_tab(&mut self, n: usize) {
        for _ in 0..n {
            let mut x = self.x.saturating_sub(1);
            while x > 0 && !self.tabs[x] {
                x -= 1;
            }
            self.x = x;
        }
        self.pending_wrap = false;
    }

    // --- Screens ---------------------------------------------------------------------------

    fn enter_alt(&mut self, clear: bool) {
        if self.alt_active {
            return;
        }
        self.alt_active = true;
        self.switched = true;
        if clear {
            let (cols, rows) = (self.cols, self.rows);
            self.alt.lines = (0..rows).map(|_| Line::new(cols, 0)).collect();
        }
        for l in self.alt.lines.iter_mut() {
            l.dirty = true;
        }
        self.alt.dirty_from = 0;
    }

    fn leave_alt(&mut self) {
        if !self.alt_active {
            return;
        }
        self.alt_active = false;
        self.switched = true;
        // The images of the alternate screen go with it.
        self.images_cleared = Some(true);
        // The screen of the normal buffer is shown again as it was.
        let rows = self.rows;
        let base = self.normal.base(rows);
        for i in base..self.normal.lines.len() {
            self.normal.touch(i);
        }
    }

    fn reset(&mut self) {
        let (cols, rows) = (self.cols, self.rows);
        let max = self.normal.max_scrollback;
        let version = std::mem::take(&mut self.version);
        let cell_px = self.cell_px;
        let trimmed = self.normal.trimmed + self.normal.lines.len();
        *self = Term::new(cols, rows, max);
        self.version = version;
        self.cell_px = cell_px;
        // The page drops everything it had: the old lines are counted as trimmed.
        self.normal.trimmed = trimmed;
        self.switched = true;
        self.images_cleared = Some(false);
    }

    fn soft_reset(&mut self) {
        self.modes.insert = false;
        self.modes.origin = false;
        self.modes.wrap = true;
        self.modes.app_cursor = false;
        self.modes.app_keypad = false;
        self.modes.cursor_visible = true;
        self.attr = Attr::default();
        self.top = 0;
        self.bottom = self.rows - 1;
        self.charsets = [Charset::Ascii; 4];
        self.gl = 0;
        self.pending_wrap = false;
    }

    // --- SGR -------------------------------------------------------------------------------

    fn sgr(&mut self, params: &Params) {
        if params.len() == 0 {
            self.attr = Attr { link: self.attr.link, ..Attr::default() };
            return;
        }
        let groups: Vec<Vec<Option<u32>>> = params.iter().map(|g| g.to_vec()).collect();
        let mut i = 0;
        while i < groups.len() {
            let g = &groups[i];
            let p = g.first().copied().flatten().unwrap_or(0);
            let a = &mut self.attr;
            match p {
                0 => *a = Attr { link: a.link, ..Attr::default() },
                1 => a.flags |= BOLD,
                2 => a.flags |= DIM,
                3 => a.flags |= ITALIC,
                4 => {
                    let style = if g.len() > 1 { g[1].unwrap_or(1).min(5) as u16 } else { 1 };
                    a.flags = (a.flags & !UNDERLINE_MASK) | (style << UNDERLINE_SHIFT);
                }
                5 | 6 => a.flags |= BLINK,
                7 => a.flags |= INVERSE,
                8 => a.flags |= INVISIBLE,
                9 => a.flags |= STRIKE,
                21 => a.flags = (a.flags & !UNDERLINE_MASK) | (2 << UNDERLINE_SHIFT),
                22 => a.flags &= !(BOLD | DIM),
                23 => a.flags &= !ITALIC,
                24 => a.flags &= !UNDERLINE_MASK,
                25 => a.flags &= !BLINK,
                27 => a.flags &= !INVERSE,
                28 => a.flags &= !INVISIBLE,
                29 => a.flags &= !STRIKE,
                30..=37 => a.fg = PALETTE | (p - 30),
                39 => a.fg = 0,
                40..=47 => a.bg = PALETTE | (p - 40),
                49 => a.bg = 0,
                53 => a.flags |= OVERLINE,
                55 => a.flags &= !OVERLINE,
                59 => a.ul = 0,
                90..=97 => a.fg = PALETTE | (p - 90 + 8),
                100..=107 => a.bg = PALETTE | (p - 100 + 8),
                38 | 48 | 58 => {
                    let (color, used) = if g.len() > 1 {
                        // Colon form: 38:5:n or 38:2:[colorspace]:r:g:b.
                        (extended_color(&g[1..], true), 0)
                    } else {
                        // Semicolon form: the colour takes the next parameters.
                        let rest: Vec<Option<u32>> = groups[i + 1..].iter().map(|g| g.first().copied().flatten()).collect();
                        let used = match rest.first().copied().flatten() {
                            Some(5) => 2,
                            Some(2) => 4,
                            _ => 0,
                        };
                        (extended_color(&rest, false), used)
                    };
                    if let Some(color) = color {
                        match p {
                            38 => a.fg = color,
                            48 => a.bg = color,
                            _ => a.ul = color,
                        }
                    }
                    i += used;
                }
                _ => {}
            }
            i += 1;
        }
    }

    // --- Modes -----------------------------------------------------------------------------

    fn set_mode(&mut self, params: &Params, private: bool, on: bool) {
        for g in params.iter() {
            let Some(mode) = g.first().copied().flatten() else { continue };
            if !private {
                match mode {
                    4 => self.modes.insert = on,
                    20 => self.modes.newline = on,
                    _ => {}
                }
                continue;
            }
            match mode {
                1 => self.modes.app_cursor = on,
                5 => {
                    self.modes.reverse = on;
                    self.touch_screen();
                }
                6 => {
                    self.modes.origin = on;
                    self.goto(0, 0);
                }
                7 => self.modes.wrap = on,
                9 => self.modes.mouse = if on { Mouse::Press } else { Mouse::Off },
                12 => {}
                25 => self.modes.cursor_visible = on,
                47 | 1047 => {
                    if on {
                        self.enter_alt(mode == 1047);
                    } else {
                        if mode == 1047 && self.alt_active {
                            let (cols, rows) = (self.cols, self.rows);
                            self.alt.lines = (0..rows).map(|_| Line::new(cols, 0)).collect();
                        }
                        self.leave_alt();
                    }
                }
                1000 => self.modes.mouse = if on { Mouse::Normal } else { Mouse::Off },
                1002 => self.modes.mouse = if on { Mouse::Button } else { Mouse::Off },
                1003 => self.modes.mouse = if on { Mouse::Any } else { Mouse::Off },
                1004 => self.modes.focus = on,
                1005 => self.modes.mouse_encoding = if on { MouseEncoding::Utf8 } else { MouseEncoding::Default },
                1006 => self.modes.mouse_encoding = if on { MouseEncoding::Sgr } else { MouseEncoding::Default },
                1007 => self.modes.alt_scroll = on,
                1015 => self.modes.mouse_encoding = if on { MouseEncoding::Urxvt } else { MouseEncoding::Default },
                1048 => {
                    if on {
                        self.save_cursor()
                    } else {
                        self.restore_cursor()
                    }
                }
                1049 => {
                    if on {
                        self.save_cursor();
                        self.enter_alt(true);
                        // The alternate screen keeps its own saved cursor, starting from here.
                        let saved = self.normal.saved;
                        self.alt.saved = saved;
                    } else {
                        self.leave_alt();
                        self.restore_cursor();
                    }
                }
                2004 => self.modes.bracketed_paste = on,
                _ => {}
            }
        }
    }

    fn mode_state(&self, mode: u32, private: bool) -> u8 {
        let flag = |b: bool| if b { 1 } else { 2 };
        if !private {
            return match mode {
                4 => flag(self.modes.insert),
                20 => flag(self.modes.newline),
                _ => 0,
            };
        }
        match mode {
            1 => flag(self.modes.app_cursor),
            5 => flag(self.modes.reverse),
            6 => flag(self.modes.origin),
            7 => flag(self.modes.wrap),
            9 => flag(self.modes.mouse == Mouse::Press),
            25 => flag(self.modes.cursor_visible),
            47 | 1047 | 1049 => flag(self.alt_active),
            1000 => flag(self.modes.mouse == Mouse::Normal),
            1002 => flag(self.modes.mouse == Mouse::Button),
            1003 => flag(self.modes.mouse == Mouse::Any),
            1004 => flag(self.modes.focus),
            1005 => flag(self.modes.mouse_encoding == MouseEncoding::Utf8),
            1006 => flag(self.modes.mouse_encoding == MouseEncoding::Sgr),
            1015 => flag(self.modes.mouse_encoding == MouseEncoding::Urxvt),
            2004 => flag(self.modes.bracketed_paste),
            // Synchronized output: accepted (the page draws once per read anyway).
            2026 => 2,
            _ => 0,
        }
    }

    fn touch_screen(&mut self) {
        let rows = self.rows;
        let buf = self.buf();
        let base = buf.base(rows);
        for i in base..buf.lines.len() {
            buf.touch(i);
        }
    }

    // --- OSC -------------------------------------------------------------------------------

    fn hyperlink(&mut self, uri: &str) {
        if uri.is_empty() {
            self.attr.link = 0;
            return;
        }
        let id = match self.links.iter().position(|u| u == uri) {
            Some(i) => i as u32 + 1,
            None => {
                if self.links.len() >= 10_000 {
                    self.links.clear();
                }
                self.links.push(uri.to_string());
                let id = self.links.len() as u32;
                self.new_links.push(id);
                id
            }
        };
        self.attr.link = id;
    }

    // --- Update for the page ----------------------------------------------------------------

    /// The binary update the page applies: everything that changed since the last call, or
    /// `None` when nothing did.
    pub fn take_update(&mut self) -> Option<Vec<u8>> {
        let alt = self.alt_active;
        let buf = if alt { &self.alt } else { &self.normal };
        let any_dirty = buf.dirty_from < buf.lines.len() && buf.lines.iter().skip(buf.dirty_from).any(|l| l.dirty);
        let cursor_line = self.abs(self.y);
        // Changes of the cursor, modes or title alone still need an update.
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(&(self.cols as u16).to_le_bytes());
        out.extend_from_slice(&(self.rows as u16).to_le_bytes());
        let m = &self.modes;
        let flags: u8 = (alt as u8)
            | (m.cursor_visible as u8) << 1
            | (m.app_cursor as u8) << 2
            | (m.bracketed_paste as u8) << 3
            | (m.focus as u8) << 4
            | (m.app_keypad as u8) << 5
            | (m.reverse as u8) << 6
            | (self.bell as u8) << 7;
        out.push(flags);
        out.push(m.mouse as u8);
        out.push(m.mouse_encoding as u8);
        out.push(self.cursor_style);
        out.push(self.switched as u8 | (m.alt_scroll as u8) << 1);
        let buf = if alt { &self.alt } else { &self.normal };
        out.extend_from_slice(&(buf.lines.len() as u32).to_le_bytes());
        out.extend_from_slice(&(buf.trimmed as u32).to_le_bytes());
        out.extend_from_slice(&(self.x as u32).to_le_bytes());
        out.extend_from_slice(&(cursor_line as u32).to_le_bytes());
        if self.title_changed {
            let t = self.title.as_bytes();
            let n = t.len().min(4096);
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&t[..n]);
        } else {
            out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        }
        out.extend_from_slice(&(self.new_links.len() as u32).to_le_bytes());
        for &id in &self.new_links {
            let uri = self.links[id as usize - 1].as_bytes();
            let n = uri.len().min(8192);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&uri[..n]);
        }

        // Cells with combining marks carry their whole text in this table.
        let mut strings: Vec<String> = Vec::new();
        let count_at = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut count = 0u32;
        if any_dirty {
            for (index, line) in buf.lines.iter().enumerate().skip(buf.dirty_from) {
                if !line.dirty {
                    continue;
                }
                count += 1;
                out.extend_from_slice(&(index as u32).to_le_bytes());
                out.push(line.wrapped as u8);
                out.extend_from_slice(&(line.cells.len() as u16).to_le_bytes());
                for (x, c) in line.cells.iter().enumerate() {
                    let mut ch = c.ch as u32;
                    if !line.marks.is_empty() {
                        if let Some((_, m)) = line.marks.iter().find(|(mx, _)| *mx as usize == x) {
                            strings.push(format!("{}{}", c.ch, m));
                            ch = 0x8000_0000 | (strings.len() as u32 - 1);
                        }
                    }
                    out.extend_from_slice(&ch.to_le_bytes());
                    out.push(c.width);
                    out.extend_from_slice(&c.attr.flags.to_le_bytes());
                    out.extend_from_slice(&c.attr.fg.to_le_bytes());
                    out.extend_from_slice(&c.attr.bg.to_le_bytes());
                    out.extend_from_slice(&c.attr.ul.to_le_bytes());
                    out.extend_from_slice(&c.attr.link.to_le_bytes());
                }
            }
        }
        out[count_at..count_at + 4].copy_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        for s in &strings {
            let b = s.as_bytes();
            out.extend_from_slice(&(b.len() as u16).to_le_bytes());
            out.extend_from_slice(b);
        }

        // Everything is sent: start counting again.
        let buf = if alt { &mut self.alt } else { &mut self.normal };
        if any_dirty {
            let from = buf.dirty_from;
            for line in buf.lines.iter_mut().skip(from) {
                line.dirty = false;
            }
        }
        buf.dirty_from = buf.lines.len();
        buf.trimmed = 0;
        self.title_changed = false;
        self.switched = false;
        self.bell = false;
        self.new_links.clear();
        Some(out)
    }
}

/// `5;n` or `2;[colorspace;]r;g;b` after 38, 48 or 58.
fn extended_color(p: &[Option<u32>], colon: bool) -> Option<u32> {
    match p.first().copied().flatten()? {
        5 => p.get(1).copied().flatten().map(|n| PALETTE | n.min(255)),
        2 => {
            // The colon form may carry a colour space id before the components.
            let comps: Vec<u32> = if colon && p.len() >= 5 {
                p[2..5].iter().map(|v| v.unwrap_or(0)).collect()
            } else {
                p[1..].iter().take(3).map(|v| v.unwrap_or(0)).collect()
            };
            if comps.len() < 3 {
                return None;
            }
            Some(RGB | (comps[0].min(255) << 16) | (comps[1].min(255) << 8) | comps[2].min(255))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Escape sequences.

impl Handler for Term {
    fn print(&mut self, c: char) {
        self.print_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell = true,
            0x08 => {
                if self.pending_wrap {
                    self.pending_wrap = false;
                } else if self.x > 0 {
                    self.x -= 1;
                }
            }
            0x09 => self.tab(1),
            0x0A..=0x0C => {
                self.linefeed();
                if self.modes.newline {
                    self.x = 0;
                }
            }
            0x0D => {
                self.x = 0;
                self.pending_wrap = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            _ => {}
        }
    }

    fn esc(&mut self, intermediates: &[u8], action: u8) {
        match (intermediates, action) {
            ([], b'7') => self.save_cursor(),
            ([], b'8') => self.restore_cursor(),
            ([], b'D') => self.linefeed(),
            ([], b'E') => {
                self.linefeed();
                self.x = 0;
            }
            ([], b'H') => {
                let x = self.x;
                self.tabs[x] = true;
            }
            ([], b'M') => self.reverse_index(),
            ([], b'c') => self.reset(),
            ([], b'=') => self.modes.app_keypad = true,
            ([], b'>') => self.modes.app_keypad = false,
            ([b'#'], b'8') => {
                // DECALN: fill the screen with E.
                for y in 0..self.rows {
                    let line = self.line(y);
                    for c in line.cells.iter_mut() {
                        *c = Cell { ch: 'E', width: 1, attr: Attr::default() };
                    }
                    line.marks.clear();
                }
                self.goto(0, 0);
            }
            ([slot @ (b'(' | b')' | b'*' | b'+')], set) => {
                let i = (*slot - b'(') as usize;
                self.charsets[i] = if set == b'0' { Charset::Graphics } else { Charset::Ascii };
            }
            _ => {}
        }
    }

    fn csi(&mut self, p: &Params, private: Option<u8>, intermediates: &[u8], action: u8) {
        let n = |i: usize| p.get(i, 1) as usize;
        match (private, intermediates, action) {
            (None, [], b'@') => {
                let (x, y, bg, cols) = (self.x, self.y, self.attr.bg, self.cols);
                let count = n(0).min(cols - x);
                self.clear_wide(y, x);
                let line = self.line(y);
                for _ in 0..count {
                    line.cells.insert(x, Cell::blank(bg));
                }
                line.cells.truncate(cols);
                line.marks.clear();
                self.pending_wrap = false;
            }
            (None, [], b'A') => {
                let min = if self.y >= self.top { self.top } else { 0 };
                self.y = self.y.saturating_sub(n(0)).max(min);
                self.pending_wrap = false;
            }
            (None, [], b'B' | b'e') => {
                let max = if self.y <= self.bottom { self.bottom } else { self.rows - 1 };
                self.y = (self.y + n(0)).min(max);
                self.pending_wrap = false;
            }
            (None, [], b'C' | b'a') => {
                self.x = (self.x + n(0)).min(self.cols - 1);
                self.pending_wrap = false;
            }
            (None, [], b'D') => {
                self.x = self.x.saturating_sub(n(0));
                self.pending_wrap = false;
            }
            (None, [], b'E') => {
                let max = if self.y <= self.bottom { self.bottom } else { self.rows - 1 };
                self.y = (self.y + n(0)).min(max);
                self.x = 0;
                self.pending_wrap = false;
            }
            (None, [], b'F') => {
                let min = if self.y >= self.top { self.top } else { 0 };
                self.y = self.y.saturating_sub(n(0)).max(min);
                self.x = 0;
                self.pending_wrap = false;
            }
            (None, [], b'G' | b'`') => {
                self.x = (n(0) - 1).min(self.cols - 1);
                self.pending_wrap = false;
            }
            (None, [], b'H' | b'f') => self.goto(n(1) - 1, n(0) - 1),
            (None, [], b'I') => self.tab(n(0)),
            (None | Some(b'?'), [], b'J') => {
                let (x, y, rows) = (self.x, self.y, self.rows);
                match p.raw(0).unwrap_or(0) {
                    0 => {
                        let cols = self.cols;
                        self.erase_cells(y, x, cols);
                        for row in y + 1..rows {
                            self.erase_line(row);
                        }
                    }
                    1 => {
                        self.erase_cells(y, 0, x + 1);
                        for row in 0..y {
                            self.erase_line(row);
                        }
                    }
                    2 => {
                        for row in 0..rows {
                            self.erase_line(row);
                        }
                        self.images_cleared = Some(self.alt_active);
                    }
                    3 => {
                        self.images_cleared = Some(self.alt_active);
                        if !self.alt_active {
                            let drop = self.normal.base(rows);
                            for _ in 0..drop {
                                self.normal.lines.pop_front();
                            }
                            self.normal.trimmed += drop;
                            self.normal.dirty_from = self.normal.dirty_from.saturating_sub(drop);
                        }
                    }
                    _ => {}
                }
                self.pending_wrap = false;
            }
            (None | Some(b'?'), [], b'K') => {
                let (x, y, cols) = (self.x, self.y, self.cols);
                match p.raw(0).unwrap_or(0) {
                    0 => self.erase_cells(y, x, cols),
                    1 => self.erase_cells(y, 0, x + 1),
                    2 => self.erase_cells(y, 0, cols),
                    _ => {}
                }
                self.pending_wrap = false;
            }
            (None, [], b'L') => {
                if self.y >= self.top && self.y <= self.bottom {
                    let top = self.top;
                    self.top = self.y;
                    self.scroll_down(n(0));
                    self.top = top;
                    self.x = 0;
                }
                self.pending_wrap = false;
            }
            (None, [], b'M') => {
                if self.y >= self.top && self.y <= self.bottom {
                    let top = self.top;
                    self.top = self.y;
                    // Lines deleted inside the screen never go to the scrollback.
                    self.scroll_up_region_only(n(0));
                    self.top = top;
                    self.x = 0;
                }
                self.pending_wrap = false;
            }
            (None, [], b'P') => {
                let (x, y, bg, cols) = (self.x, self.y, self.attr.bg, self.cols);
                let count = n(0).min(cols - x);
                self.clear_wide(y, x);
                let line = self.line(y);
                for _ in 0..count {
                    line.cells.remove(x);
                    line.cells.push(Cell::blank(bg));
                }
                line.marks.clear();
                self.pending_wrap = false;
            }
            (None, [], b'S') => self.scroll_up_region_only(n(0)),
            (None, [], b'T') => self.scroll_down(n(0)),
            (None, [], b'X') => {
                let (x, y) = (self.x, self.y);
                self.erase_cells(y, x, x + n(0));
                self.pending_wrap = false;
            }
            (None, [], b'Z') => self.back_tab(n(0)),
            (None, [], b'b') => {
                if let Some(c) = self.last_char {
                    for _ in 0..n(0).min(65535) {
                        self.print_char(c);
                    }
                }
            }
            (None | Some(b'?'), [], b'c') => {
                if p.raw(0).unwrap_or(0) == 0 {
                    self.reply("\x1b[?62;22c");
                }
            }
            (Some(b'>'), [], b'c') => {
                if p.raw(0).unwrap_or(0) == 0 {
                    self.reply("\x1b[>1;10;0c");
                }
            }
            (None, [], b'd') => {
                let y = n(0) - 1;
                let x = self.x;
                self.goto(x, y);
            }
            (None, [], b'g') => match p.raw(0).unwrap_or(0) {
                0 => {
                    let x = self.x;
                    self.tabs[x] = false;
                }
                3 => self.tabs.iter_mut().for_each(|t| *t = false),
                _ => {}
            },
            (None, [], b'h') => self.set_mode(p, false, true),
            (None, [], b'l') => self.set_mode(p, false, false),
            (Some(b'?'), [], b'h') => self.set_mode(p, true, true),
            (Some(b'?'), [], b'l') => self.set_mode(p, true, false),
            (None, [], b'm') => self.sgr(p),
            (None, [], b'n') => match p.raw(0).unwrap_or(0) {
                5 => self.reply("\x1b[0n"),
                6 => {
                    let y = if self.modes.origin { self.y - self.top } else { self.y };
                    let s = format!("\x1b[{};{}R", y + 1, self.x + 1);
                    self.reply(&s);
                }
                _ => {}
            },
            (Some(b'?'), [], b'n') => {
                if p.raw(0) == Some(6) {
                    let s = format!("\x1b[?{};{}R", self.y + 1, self.x + 1);
                    self.reply(&s);
                }
            }
            (None, [], b'r') => {
                let top = p.get(0, 1) as usize - 1;
                let bottom = (p.get(1, self.rows as u32) as usize).min(self.rows) - 1;
                if top < bottom {
                    self.top = top;
                    self.bottom = bottom;
                    self.goto(0, 0);
                }
            }
            (None, [], b's') => self.save_cursor(),
            (None, [], b'u') => self.restore_cursor(),
            (None, [], b't') => {
                let (cw, ch) = self.cell_px;
                let s = match p.raw(0).unwrap_or(0) {
                    14 => format!("\x1b[4;{};{}t", ch as usize * self.rows, cw as usize * self.cols),
                    16 => format!("\x1b[6;{ch};{cw}t"),
                    18 => format!("\x1b[8;{};{}t", self.rows, self.cols),
                    _ => String::new(),
                };
                if !s.is_empty() {
                    self.reply(&s);
                }
            }
            (None, [b' '], b'q') => self.cursor_style = p.raw(0).unwrap_or(0).min(6) as u8,
            (None, [b'!'], b'p') => self.soft_reset(),
            (Some(b'?') | None, [b'$'], b'p') => {
                let mode = p.raw(0).unwrap_or(0);
                let state = self.mode_state(mode, private.is_some());
                let s = format!("\x1b[{}{};{}$y", if private.is_some() { "?" } else { "" }, mode, state);
                self.reply(&s);
            }
            (Some(b'>'), [], b'q') => {
                let s = format!("\x1bP>|soplos-terminal {}\x1b\\", self.version);
                self.reply(&s);
            }
            // The kitty keyboard protocol is not spoken: say so, programs fall back.
            (Some(b'?'), [], b'u') => {}
            _ => {}
        }
    }

    fn osc(&mut self, data: &[u8]) {
        let text = String::from_utf8_lossy(data);
        let (code, rest) = match text.split_once(';') {
            Some((c, r)) => (c, r),
            None => (text.as_ref(), ""),
        };
        match code {
            "0" | "2" => {
                self.title = rest.chars().take(1024).collect();
                self.title_changed = true;
            }
            "7" => {
                // file://host/path
                let path = rest.strip_prefix("file://").and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or(rest);
                self.cwd = Some(percent_decode(path));
            }
            "8" => {
                let uri = rest.split_once(';').map(|(_, u)| u).unwrap_or("");
                self.hyperlink(uri);
            }
            _ => {}
        }
    }

    fn dcs(&mut self, _params: &Params, _private: Option<u8>, intermediates: &[u8], action: u8, data: &[u8]) {
        // DECRQSS: report a setting.
        if intermediates == b"$" && action == b'q' {
            let s = match data {
                b"m" => "\x1bP1$r0m\x1b\\".to_string(),
                b" q" => format!("\x1bP1$r{} q\x1b\\", self.cursor_style),
                b"r" => format!("\x1bP1$r{};{}r\x1b\\", self.top + 1, self.bottom + 1),
                _ => "\x1bP0$r\x1b\\".to_string(),
            };
            self.reply(&s);
        }
    }
}

impl Term {
    /// Scroll the region up without sending lines to the scrollback (SU, DL).
    fn scroll_up_region_only(&mut self, n: usize) {
        let n = n.min(self.bottom - self.top + 1);
        let top = self.abs(self.top);
        let bottom = self.abs(self.bottom);
        let blank = self.blank_line();
        let buf = self.buf();
        for _ in 0..n {
            buf.lines.remove(top);
            buf.lines.insert(bottom, blank.clone());
        }
        for i in top..=bottom {
            buf.touch(i);
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------------------------

/// The parser and the terminal together: bytes in, screen updates out.
pub struct Emulator {
    parser: Parser,
    pub term: Term,
}

impl Emulator {
    pub fn new(cols: usize, rows: usize, max_scrollback: usize) -> Emulator {
        Emulator { parser: Parser::new(), term: Term::new(cols, rows, max_scrollback) }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    pub fn take_update(&mut self) -> Option<Vec<u8>> {
        self.term.take_update()
    }
}

#[cfg(test)]
mod tests;
