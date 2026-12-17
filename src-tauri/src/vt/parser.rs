//! The byte parser: a VT500 state machine (after Paul Williams' description) that turns the
//! output of a program into printed characters, control codes and escape sequences, with
//! UTF-8 decoding in between.

/// Numeric parameters of a control sequence. Each parameter may have sub-parameters, separated
/// by colons (`4:3` for a curly underline, `38:2::255:0:0` for a colour).
#[derive(Default, Debug, Clone)]
pub struct Params {
    groups: Vec<Vec<Option<u32>>>,
}

impl Params {
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    /// Parameter `i`, or `default` when it is missing or zero.
    pub fn get(&self, i: usize, default: u32) -> u32 {
        match self.groups.get(i).and_then(|g| g.first().copied().flatten()) {
            Some(0) | None => default,
            Some(v) => v,
        }
    }

    /// Parameter `i` as written, zero included; `None` when missing.
    pub fn raw(&self, i: usize) -> Option<u32> {
        self.groups.get(i).and_then(|g| g.first().copied().flatten())
    }

    /// The parameter `i` with its sub-parameters.
    #[allow(dead_code)]
    pub fn group(&self, i: usize) -> &[Option<u32>] {
        self.groups.get(i).map(|g| g.as_slice()).unwrap_or(&[])
    }

    pub fn iter(&self) -> impl Iterator<Item = &[Option<u32>]> {
        self.groups.iter().map(|g| g.as_slice())
    }

    fn clear(&mut self) {
        self.groups.clear();
    }

    fn digit(&mut self, d: u8) {
        if self.groups.is_empty() {
            self.groups.push(vec![None]);
        }
        let slot = self.groups.last_mut().unwrap().last_mut().unwrap();
        let v = slot.unwrap_or(0).saturating_mul(10).saturating_add((d - b'0') as u32);
        *slot = Some(v.min(65535));
    }

    fn next_param(&mut self) {
        if self.groups.is_empty() {
            self.groups.push(vec![None]);
        }
        if self.groups.len() < 32 {
            self.groups.push(vec![None]);
        }
    }

    fn next_sub(&mut self) {
        if self.groups.is_empty() {
            self.groups.push(vec![None]);
        }
        let g = self.groups.last_mut().unwrap();
        if g.len() < 16 {
            g.push(None);
        }
    }
}

/// What the parser finds, in order.
pub trait Handler {
    fn print(&mut self, c: char);
    /// A C0 or C1 control code.
    fn execute(&mut self, byte: u8);
    /// `CSI [private] params [intermediates] final`.
    fn csi(&mut self, params: &Params, private: Option<u8>, intermediates: &[u8], action: u8);
    /// `ESC [intermediates] final`.
    fn esc(&mut self, intermediates: &[u8], action: u8);
    /// The text of an operating system command, without its terminator.
    fn osc(&mut self, data: &[u8]);
    /// A device control string: its parameters, intermediates, final byte and data.
    fn dcs(&mut self, params: &Params, private: Option<u8>, intermediates: &[u8], action: u8, data: &[u8]);
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    OscString,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    /// SOS, PM and APC strings: read and dropped.
    IgnoreString,
}

const MAX_STRING: usize = 1 << 20;

pub struct Parser {
    state: State,
    params: Params,
    private: Option<u8>,
    intermediates: Vec<u8>,
    string: Vec<u8>,
    dcs_action: u8,
    /// ESC seen inside a string: the next byte decides if it is the terminator.
    string_escape: bool,
    utf8: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Self {
        Parser {
            state: State::Ground,
            params: Params::default(),
            private: None,
            intermediates: Vec::new(),
            string: Vec::new(),
            dcs_action: 0,
            string_escape: false,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
        }
    }

    pub fn advance(&mut self, handler: &mut dyn Handler, bytes: &[u8]) {
        for &b in bytes {
            self.byte(handler, b);
        }
    }

    fn clear(&mut self) {
        self.params.clear();
        self.private = None;
        self.intermediates.clear();
    }

    fn byte(&mut self, h: &mut dyn Handler, b: u8) {
        // Strings end with BEL or ESC \; any other byte belongs to them.
        if matches!(self.state, State::OscString | State::DcsPassthrough | State::DcsIgnore | State::IgnoreString) {
            self.string_byte(h, b);
            return;
        }

        if self.state == State::Ground && self.utf8_need > 0 {
            if (0x80..0xC0).contains(&b) {
                self.utf8[self.utf8_len] = b;
                self.utf8_len += 1;
                if self.utf8_len == self.utf8_need {
                    let c = std::str::from_utf8(&self.utf8[..self.utf8_len]).ok().and_then(|s| s.chars().next()).unwrap_or('\u{FFFD}');
                    self.utf8_need = 0;
                    self.utf8_len = 0;
                    h.print(c);
                }
                return;
            }
            // A broken sequence: show the replacement character and read this byte afresh.
            self.utf8_need = 0;
            self.utf8_len = 0;
            h.print('\u{FFFD}');
        }

        // Codes that act the same in every state.
        match b {
            0x18 | 0x1A => {
                self.state = State::Ground;
                h.execute(b);
                return;
            }
            0x1B => {
                self.clear();
                self.state = State::Escape;
                return;
            }
            _ => {}
        }

        match self.state {
            State::Ground => match b {
                0x00..=0x1F => h.execute(b),
                0x20..=0x7E => h.print(b as char),
                0x7F => {}
                0xC2..=0xDF => self.utf8_start(b, 2),
                0xE0..=0xEF => self.utf8_start(b, 3),
                0xF0..=0xF4 => self.utf8_start(b, 4),
                _ => h.print('\u{FFFD}'),
            },
            State::Escape => match b {
                0x00..=0x1F => h.execute(b),
                0x20..=0x2F => {
                    self.intermediates.push(b);
                    self.state = State::EscapeIntermediate;
                }
                b'[' => {
                    self.clear();
                    self.state = State::CsiEntry;
                }
                b']' => {
                    self.string.clear();
                    self.state = State::OscString;
                }
                b'P' => {
                    self.clear();
                    self.state = State::DcsEntry;
                }
                b'X' | b'^' | b'_' => {
                    self.string.clear();
                    self.state = State::IgnoreString;
                }
                0x30..=0x7E => {
                    h.esc(&self.intermediates, b);
                    self.state = State::Ground;
                }
                _ => self.state = State::Ground,
            },
            State::EscapeIntermediate => match b {
                0x00..=0x1F => h.execute(b),
                0x20..=0x2F => self.intermediates.push(b),
                0x30..=0x7E => {
                    h.esc(&self.intermediates, b);
                    self.state = State::Ground;
                }
                _ => self.state = State::Ground,
            },
            State::CsiEntry | State::CsiParam => match b {
                0x00..=0x1F => h.execute(b),
                b'0'..=b'9' => {
                    self.params.digit(b);
                    self.state = State::CsiParam;
                }
                b';' => {
                    self.params.next_param();
                    self.state = State::CsiParam;
                }
                b':' => {
                    self.params.next_sub();
                    self.state = State::CsiParam;
                }
                b'<'..=b'?' => {
                    if self.state == State::CsiEntry {
                        self.private = Some(b);
                    } else {
                        self.state = State::CsiIgnore;
                    }
                }
                0x20..=0x2F => {
                    self.intermediates.push(b);
                    self.state = State::CsiIntermediate;
                }
                0x40..=0x7E => {
                    h.csi(&self.params, self.private, &self.intermediates, b);
                    self.state = State::Ground;
                }
                _ => self.state = State::CsiIgnore,
            },
            State::CsiIntermediate => match b {
                0x00..=0x1F => h.execute(b),
                0x20..=0x2F => self.intermediates.push(b),
                0x40..=0x7E => {
                    h.csi(&self.params, self.private, &self.intermediates, b);
                    self.state = State::Ground;
                }
                _ => self.state = State::CsiIgnore,
            },
            State::CsiIgnore => match b {
                0x00..=0x1F => h.execute(b),
                0x40..=0x7E => self.state = State::Ground,
                _ => {}
            },
            State::DcsEntry | State::DcsParam => match b {
                b'0'..=b'9' => {
                    self.params.digit(b);
                    self.state = State::DcsParam;
                }
                b';' => {
                    self.params.next_param();
                    self.state = State::DcsParam;
                }
                b':' => self.params.next_sub(),
                b'<'..=b'?' => {
                    if self.state == State::DcsEntry {
                        self.private = Some(b);
                    } else {
                        self.string.clear();
                        self.state = State::DcsIgnore;
                    }
                }
                0x20..=0x2F => {
                    self.intermediates.push(b);
                    self.state = State::DcsIntermediate;
                }
                0x40..=0x7E => {
                    self.dcs_action = b;
                    self.string.clear();
                    self.state = State::DcsPassthrough;
                }
                _ => {}
            },
            State::DcsIntermediate => match b {
                0x20..=0x2F => self.intermediates.push(b),
                0x40..=0x7E => {
                    self.dcs_action = b;
                    self.string.clear();
                    self.state = State::DcsPassthrough;
                }
                _ => {
                    self.string.clear();
                    self.state = State::DcsIgnore;
                }
            },
            State::OscString | State::DcsPassthrough | State::DcsIgnore | State::IgnoreString => unreachable!(),
        }
    }

    fn utf8_start(&mut self, b: u8, need: usize) {
        self.utf8[0] = b;
        self.utf8_len = 1;
        self.utf8_need = need;
    }

    fn string_byte(&mut self, h: &mut dyn Handler, b: u8) {
        if self.string_escape {
            self.string_escape = false;
            if b == b'\\' {
                self.finish_string(h);
                return;
            }
            // ESC followed by something else ends the string and starts a new sequence.
            self.finish_string(h);
            self.clear();
            self.state = State::Escape;
            self.byte(h, b);
            return;
        }
        match b {
            0x1B => self.string_escape = true,
            0x07 => self.finish_string(h),
            0x18 | 0x1A => {
                self.string.clear();
                self.state = State::Ground;
            }
            _ => {
                if self.string.len() < MAX_STRING {
                    self.string.push(b);
                }
            }
        }
    }

    fn finish_string(&mut self, h: &mut dyn Handler) {
        match self.state {
            State::OscString => h.osc(&self.string),
            State::DcsPassthrough => h.dcs(&self.params, self.private, &self.intermediates, self.dcs_action, &self.string),
            _ => {}
        }
        self.string.clear();
        self.state = State::Ground;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Handler for Log {
        fn print(&mut self, c: char) {
            self.0.push(format!("p{c}"));
        }
        fn execute(&mut self, b: u8) {
            self.0.push(format!("x{b}"));
        }
        fn csi(&mut self, p: &Params, private: Option<u8>, i: &[u8], a: u8) {
            let groups: Vec<String> = p.iter().map(|g| g.iter().map(|v| v.map(|n| n.to_string()).unwrap_or_default()).collect::<Vec<_>>().join(":")).collect();
            self.0.push(format!("c{}{}{}{}", private.map(|c| c as char).unwrap_or(' '), groups.join(";"), String::from_utf8_lossy(i), a as char));
        }
        fn esc(&mut self, i: &[u8], a: u8) {
            self.0.push(format!("e{}{}", String::from_utf8_lossy(i), a as char));
        }
        fn osc(&mut self, d: &[u8]) {
            self.0.push(format!("o{}", String::from_utf8_lossy(d)));
        }
        fn dcs(&mut self, _p: &Params, _private: Option<u8>, i: &[u8], a: u8, d: &[u8]) {
            self.0.push(format!("d{}{}{}", String::from_utf8_lossy(i), a as char, String::from_utf8_lossy(d)));
        }
    }

    fn run(input: &[u8]) -> Vec<String> {
        let mut p = Parser::new();
        let mut log = Log::default();
        p.advance(&mut log, input);
        log.0
    }

    #[test]
    fn text_and_controls() {
        assert_eq!(run(b"a\r\n"), ["pa", "x13", "x10"]);
        assert_eq!(run("ñ😀".as_bytes()), ["pñ", "p😀"]);
    }

    #[test]
    fn utf8_split_across_reads() {
        let mut p = Parser::new();
        let mut log = Log::default();
        let bytes = "é".as_bytes();
        p.advance(&mut log, &bytes[..1]);
        p.advance(&mut log, &bytes[1..]);
        assert_eq!(log.0, ["pé"]);
    }

    #[test]
    fn csi_with_private_and_subparameters() {
        assert_eq!(run(b"\x1b[?1049h"), ["c?1049h"]);
        assert_eq!(run(b"\x1b[4:3m"), ["c 4:3m"]);
        assert_eq!(run(b"\x1b[38:2::255:0:0m"), ["c 38:2::255:0:0m"]);
        assert_eq!(run(b"\x1b[2 q"), ["c 2 q"]);
        assert_eq!(run(b"\x1b[H"), ["c H"]);
    }

    #[test]
    fn osc_with_both_terminators() {
        assert_eq!(run(b"\x1b]0;title\x07x"), ["o0;title", "px"]);
        assert_eq!(run(b"\x1b]2;t\x1b\\"), ["o2;t"]);
    }

    #[test]
    fn strings_are_dropped_and_dcs_is_reported() {
        assert_eq!(run(b"\x1b_Gabc\x1b\\z"), ["pz"]);
        assert_eq!(run(b"\x1bP$qm\x1b\\"), ["d$qm"]);
    }

    #[test]
    fn esc_sequences() {
        assert_eq!(run(b"\x1b(0\x1b7"), ["e(0", "e7"]);
    }
}
