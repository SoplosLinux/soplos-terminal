use super::*;

fn emu(cols: usize, rows: usize) -> Emulator {
    Emulator::new(cols, rows, 100)
}

fn screen(e: &Emulator) -> Vec<String> {
    (0..e.term.rows()).map(|y| e.term.row_text(y).trim_end().to_string()).collect()
}

fn cell(e: &Emulator, x: usize, y: usize) -> Cell {
    let b = e.term.buf_ref();
    b.lines[b.base(e.term.rows()) + y].cells[x]
}

#[test]
fn prints_and_wraps() {
    let mut e = emu(5, 3);
    e.feed(b"hello world");
    assert_eq!(screen(&e), ["hello", " worl", "d"]);
    assert!(e.term.buf_ref().lines[0].wrapped);
}

#[test]
fn the_last_column_waits_before_wrapping() {
    let mut e = emu(5, 2);
    e.feed(b"abcde\r\nx");
    assert_eq!(screen(&e), ["abcde", "x"]);
}

#[test]
fn lines_scroll_into_the_scrollback() {
    let mut e = emu(4, 2);
    e.feed(b"1\r\n2\r\n3\r\n4");
    assert_eq!(screen(&e), ["3", "4"]);
    assert_eq!(e.term.buf_ref().lines.len(), 4);
    assert_eq!(e.term.buf_ref().lines[0].text().trim_end(), "1");
}

#[test]
fn scrollback_is_trimmed() {
    let mut e = Emulator::new(4, 2, 3);
    for i in 0..10 {
        e.feed(format!("{i}\r\n").as_bytes());
    }
    assert_eq!(e.term.buf_ref().lines.len(), 5);
    assert!(e.term.normal.trimmed > 0);
}

#[test]
fn cursor_movement_and_erasing() {
    let mut e = emu(6, 3);
    e.feed(b"abcdef\x1b[2;3Hxy\x1b[1;2H\x1b[K");
    assert_eq!(screen(&e), ["a", "  xy", ""]);
    e.feed(b"\x1b[2J");
    assert_eq!(screen(&e), ["", "", ""]);
}

#[test]
fn erase_uses_the_current_background() {
    let mut e = emu(4, 1);
    e.feed(b"\x1b[41m\x1b[K");
    assert_eq!(cell(&e, 2, 0).attr.bg, PALETTE | 1);
}

#[test]
fn sgr_colours_and_styles() {
    let mut e = emu(10, 1);
    e.feed(b"\x1b[1;4;31;48;2;1;2;3mA\x1b[38:2::10:20:30;4:3mB\x1b[0mC\x1b[38;5;200mD");
    let a = cell(&e, 0, 0).attr;
    assert_eq!(a.flags & BOLD, BOLD);
    assert_eq!((a.flags & UNDERLINE_MASK) >> UNDERLINE_SHIFT, 1);
    assert_eq!(a.fg, PALETTE | 1);
    assert_eq!(a.bg, RGB | 0x010203);
    let b = cell(&e, 1, 0).attr;
    assert_eq!(b.fg, RGB | 0x0a141e);
    assert_eq!((b.flags & UNDERLINE_MASK) >> UNDERLINE_SHIFT, 3);
    assert_eq!(cell(&e, 2, 0).attr, Attr::default());
    assert_eq!(cell(&e, 3, 0).attr.fg, PALETTE | 200);
}

#[test]
fn underline_alone_does_not_paint_a_background() {
    let mut e = emu(6, 1);
    e.feed(b"\x1b[4;32msudo");
    assert_eq!(cell(&e, 0, 0).attr.bg, 0);
}

#[test]
fn wide_and_combining_characters() {
    let mut e = emu(6, 2);
    e.feed("漢a\u{0301}😀".as_bytes());
    assert_eq!(cell(&e, 0, 0).width, 2);
    assert_eq!(cell(&e, 1, 0).width, 0);
    assert_eq!(e.term.row_text(0).trim_end(), "漢a\u{0301}😀");
    // A wide character at the last column goes to the next line.
    let mut e = emu(3, 2);
    e.feed("ab漢".as_bytes());
    assert_eq!(screen(&e), ["ab", "漢"]);
}

#[test]
fn alternate_screen_keeps_the_normal_one() {
    let mut e = emu(6, 2);
    e.feed(b"shell\r\n$ ");
    e.feed(b"\x1b[?1049h\x1b[H\x1b[2Jhtop");
    assert!(e.term.is_alt());
    assert_eq!(screen(&e), ["htop", ""]);
    e.feed(b"\x1b[?1049l");
    assert!(!e.term.is_alt());
    assert_eq!(screen(&e), ["shell", "$"]);
    assert_eq!(e.term.cursor(), (2, 1));
}

#[test]
fn scroll_region_and_line_insertion() {
    let mut e = emu(3, 4);
    e.feed(b"a\r\nb\r\nc\r\nd\x1b[2;3r\x1b[2;1H\x1b[L");
    assert_eq!(screen(&e), ["a", "", "b", "d"]);
    e.feed(b"\x1b[M");
    assert_eq!(screen(&e), ["a", "b", "", "d"]);
    // A newline at the bottom of the region scrolls only the region, not into the scrollback.
    e.feed(b"\x1b[3;1Hx\n");
    assert_eq!(screen(&e), ["a", "x", "", "d"]);
    assert_eq!(e.term.buf_ref().lines.len(), 4);
}

#[test]
fn insert_and_delete_characters() {
    let mut e = emu(6, 1);
    e.feed(b"abcdef\x1b[1;2H\x1b[2@");
    assert_eq!(screen(&e), ["a  bcd"]);
    e.feed(b"\x1b[3P");
    assert_eq!(screen(&e), ["acd"]);
}

#[test]
fn answers_to_the_program() {
    let mut e = emu(80, 24);
    e.term.set_cell_pixels(9, 18);
    e.feed(b"\x1b[3;5H\x1b[6n\x1b[5n\x1b[c\x1b[14t\x1b[16t\x1b[18t\x1b[?2004$p");
    let r = String::from_utf8(e.term.take_replies()).unwrap();
    assert_eq!(r, "\x1b[3;5R\x1b[0n\x1b[?62;22c\x1b[4;432;720t\x1b[6;18;9t\x1b[8;24;80t\x1b[?2004;2$y");
}

#[test]
fn modes_and_title() {
    let mut e = emu(10, 2);
    e.feed(b"\x1b[?1h\x1b[?2004h\x1b[?1006h\x1b[?1002h\x1b]0;my title\x07\x1b[5 q");
    let u = e.take_update().unwrap();
    // cols, rows, flags...
    assert_eq!(u[4] & (1 << 2), 1 << 2);
    assert_eq!(u[4] & (1 << 3), 1 << 3);
    assert_eq!(u[5], Mouse::Button as u8);
    assert_eq!(u[6], MouseEncoding::Sgr as u8);
    assert_eq!(u[7], 5);
    assert_eq!(e.term.title(), "my title");
}

#[test]
fn charset_line_drawing() {
    let mut e = emu(4, 1);
    e.feed(b"\x1b(0lqk\x1b(Bq");
    assert_eq!(screen(&e), ["┌─┐q"]);
}

#[test]
fn updates_send_only_changed_lines() {
    let mut e = emu(4, 3);
    let first = e.take_update().unwrap();
    assert!(first.len() > 40);
    e.feed(b"\x1b[2;1Hx");
    let u = e.take_update().unwrap();
    // Header + one line of 4 cells of 23 bytes.
    let lines_at = u.len() - 4 - (4 + 1 + 2 + 4 * 23) - 4;
    let count = u32::from_le_bytes(u[lines_at..lines_at + 4].try_into().unwrap());
    assert_eq!(count, 1);
    assert_eq!(u32::from_le_bytes(u[lines_at + 4..lines_at + 8].try_into().unwrap()), 1);
}

#[test]
fn osc8_hyperlinks() {
    let mut e = emu(10, 1);
    e.feed(b"\x1b]8;;https://soploslinux.com\x1b\\link\x1b]8;;\x1b\\x");
    assert_eq!(cell(&e, 0, 0).attr.link, 1);
    assert_eq!(cell(&e, 4, 0).attr.link, 0);
}

#[test]
fn full_reset() {
    let mut e = emu(4, 2);
    e.feed(b"ab\x1b[?1049h\x1bc");
    assert!(!e.term.is_alt());
    assert_eq!(screen(&e), ["", ""]);
}

#[test]
fn resize_keeps_the_cursor_line() {
    let mut e = emu(10, 4);
    e.feed(b"1\r\n2\r\n3\r\n4");
    e.term.resize(10, 2);
    assert_eq!(screen(&e), ["3", "4"]);
    assert_eq!(e.term.cursor().1, 1);
    e.term.resize(10, 4);
    assert_eq!(screen(&e), ["1", "2", "3", "4"]);
    assert_eq!(e.term.cursor().1, 3);
}
