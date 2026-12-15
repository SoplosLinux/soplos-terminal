//! The kitty graphics protocol (APC `G` sequences), the one Ghostty and kitty
//! speak and `fastfetch`, `kitten icat`, `timg`, `chafa` or `yazi` use to show
//! an image in its original quality.
//!
//! The terminal widget (xterm.js) ignores APC strings, so they are taken out of
//! the shell's output here: chunks are put together, files are read and
//! compressed data is inflated, and the page gets the result as a frame next
//! to the plain text, in order. The page draws the image; this side answers the
//! program (`OK` or an error) as the protocol asks.

use std::collections::HashMap;
use std::io::Read;

use flate2::read::ZlibDecoder;

/// Where the filtered output goes.
pub trait Sink {
    /// Plain terminal output.
    fn data(&mut self, bytes: &[u8]);
    /// A graphics command for the page: a JSON header and the pixels.
    fn frame(&mut self, header: String, payload: Vec<u8>);
    /// An answer for the program running in the terminal.
    fn reply(&mut self, text: &str);
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Normal,
    Esc,
    Apc,
    ApcEsc,
}

struct Pending {
    ctrl: HashMap<u8, String>,
    data: Vec<u8>,
}

pub struct Filter {
    state: State,
    apc: Vec<u8>,
    pending: Option<Pending>,
    next_id: u32,
}

/// An image larger than this is refused.
const MAX_BYTES: usize = 256 * 1024 * 1024;
/// A graphics command longer than this is cut.
const MAX_APC: usize = MAX_BYTES * 4 / 3 + 4096;

impl Filter {
    pub fn new() -> Self {
        Filter { state: State::Normal, apc: Vec::new(), pending: None, next_id: 0x4000_0000 }
    }

    pub fn feed(&mut self, input: &[u8], sink: &mut dyn Sink) {
        let mut i = 0;
        while i < input.len() {
            match self.state {
                State::Normal => {
                    // Everything up to the next ESC is plain output.
                    match input[i..].iter().position(|&b| b == 0x1b) {
                        Some(n) => {
                            if n > 0 {
                                sink.data(&input[i..i + n]);
                            }
                            i += n + 1;
                            self.state = State::Esc;
                        }
                        None => {
                            sink.data(&input[i..]);
                            i = input.len();
                        }
                    }
                }
                State::Esc => {
                    let b = input[i];
                    i += 1;
                    if b == b'_' {
                        self.apc.clear();
                        self.state = State::Apc;
                    } else if b == 0x1b {
                        sink.data(&[0x1b]);
                    } else {
                        sink.data(&[0x1b, b]);
                        self.state = State::Normal;
                    }
                }
                State::Apc => {
                    let b = input[i];
                    i += 1;
                    match b {
                        0x1b => self.state = State::ApcEsc,
                        0x07 => self.finish(sink),
                        _ => {
                            if self.apc.len() < MAX_APC {
                                self.apc.push(b);
                            }
                        }
                    }
                }
                State::ApcEsc => {
                    let b = input[i];
                    i += 1;
                    if b == b'\\' {
                        self.finish(sink);
                    } else {
                        self.apc.push(0x1b);
                        self.apc.push(b);
                        self.state = State::Apc;
                    }
                }
            }
        }
    }

    /// A whole APC string was read.
    fn finish(&mut self, sink: &mut dyn Sink) {
        self.state = State::Normal;
        let apc = std::mem::take(&mut self.apc);
        if apc.first() == Some(&b'G') {
            self.command(&apc[1..], sink);
        } else {
            // Not graphics: hand it on untouched.
            let mut raw = vec![0x1b, b'_'];
            raw.extend_from_slice(&apc);
            raw.extend_from_slice(&[0x1b, b'\\']);
            sink.data(&raw);
        }
    }

    fn command(&mut self, body: &[u8], sink: &mut dyn Sink) {
        let (control, payload) = match body.iter().position(|&b| b == b';') {
            Some(n) => (&body[..n], &body[n + 1..]),
            None => (body, &body[body.len()..]),
        };
        let ctrl = parse_control(control);
        let more = ctrl.get(&b'm').map(|v| v == "1").unwrap_or(false);

        // The next chunk of an image that is being sent in pieces.
        if let Some(mut pending) = self.pending.take() {
            pending.data.extend(base64(payload));
            if pending.data.len() > MAX_BYTES {
                return;
            }
            if more {
                self.pending = Some(pending);
            } else {
                self.run(pending, sink);
            }
            return;
        }

        let pending = Pending { ctrl, data: base64(payload) };
        if more {
            self.pending = Some(pending);
        } else {
            self.run(pending, sink);
        }
    }

    fn run(&mut self, p: Pending, sink: &mut dyn Sink) {
        let get = |k: u8| p.ctrl.get(&k).map(String::as_str);
        let num = |k: u8| get(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let quiet = num(b'q');
        let image_id = num(b'i');
        let image_number = num(b'I');
        let action = get(b'a').unwrap_or("t");

        // `i=ID[,I=N]` prefix of an answer.
        let ids = |id: i64| {
            let mut s = format!("i={id}");
            if image_number > 0 {
                s.push_str(&format!(",I={image_number}"));
            }
            if num(b'p') > 0 {
                s.push_str(&format!(",p={}", num(b'p')));
            }
            s
        };
        let answer = |sink: &mut dyn Sink, id: i64, result: Result<(), String>| match result {
            Ok(()) => {
                if quiet == 0 && (id > 0 || image_number > 0) {
                    sink.reply(&format!("\x1b_G{};OK\x1b\\", ids(id)));
                }
            }
            Err(e) => {
                if quiet != 2 && (id > 0 || image_number > 0) {
                    sink.reply(&format!("\x1b_G{};{e}\x1b\\", ids(id)));
                }
            }
        };

        match action {
            // A program asks whether graphics work.
            "q" => {
                let result = load(&p).map(|_| ());
                answer(sink, image_id, result);
            }
            "t" | "T" => {
                let id = if image_id > 0 {
                    image_id
                } else {
                    self.next_id += 1;
                    self.next_id as i64
                };
                match load(&p) {
                    Ok(image) => {
                        let mut header = serde_json::json!({
                            "a": action,
                            "i": id,
                            "fmt": image.format,
                            "w": image.width,
                            "h": image.height,
                        });
                        if action == "T" {
                            placement_fields(&mut header, &p.ctrl);
                        }
                        sink.frame(header.to_string(), image.bytes);
                        answer(sink, if image_id > 0 { id } else { 0 }, Ok(()));
                    }
                    Err(e) => answer(sink, if image_id > 0 { id } else { 0 }, Err(e)),
                }
            }
            "p" => {
                let mut header = serde_json::json!({ "a": "p", "i": image_id });
                placement_fields(&mut header, &p.ctrl);
                sink.frame(header.to_string(), Vec::new());
                answer(sink, image_id, Ok(()));
            }
            "d" => {
                let header = serde_json::json!({
                    "a": "d",
                    "d": get(b'd').unwrap_or("a"),
                    "i": image_id,
                    "p": num(b'p'),
                });
                sink.frame(header.to_string(), Vec::new());
            }
            _ => {}
        }
    }
}

/// How an image is placed on the screen.
fn placement_fields(header: &mut serde_json::Value, ctrl: &HashMap<u8, String>) {
    let n = |k: u8| ctrl.get(&k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let map = header.as_object_mut().unwrap();
    map.insert("p".into(), n(b'p').into());
    // Cells to cover, the part of the image to show, the offset in the first cell.
    for (key, name) in [
        (b'c', "c"),
        (b'r', "r"),
        (b'x', "x"),
        (b'y', "y"),
        (b'w', "sw"),
        (b'h', "sh"),
        (b'X', "ox"),
        (b'Y', "oy"),
        (b'z', "z"),
        (b'C', "C"),
    ] {
        map.insert(name.into(), n(key).into());
    }
}

struct Image {
    /// "png" (the file as it came) or "rgba" (width * height * 4 bytes).
    format: &'static str,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

/// Put the pixels of a command together: read the file or take the data, inflate it, check it.
fn load(p: &Pending) -> Result<Image, String> {
    let get = |k: u8| p.ctrl.get(&k).map(String::as_str);
    let num = |k: u8| get(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);

    let mut bytes = match get(b't').unwrap_or("d") {
        "d" => p.data.clone(),
        medium @ ("f" | "t") => {
            let path = String::from_utf8(p.data.clone()).map_err(|_| "EINVAL:bad path".to_string())?;
            let meta = std::fs::metadata(&path).map_err(|e| format!("ENOENT:{e}"))?;
            if !meta.is_file() || meta.len() as usize > MAX_BYTES {
                return Err("EBADF:not a usable file".into());
            }
            let all = std::fs::read(&path).map_err(|e| format!("EIO:{e}"))?;
            // A temporary file is the program's to give away, but only a marked one in /tmp.
            if medium == "t" && path.starts_with("/tmp/") && path.contains("tty-graphics-protocol") {
                let _ = std::fs::remove_file(&path);
            }
            let (offset, size) = (num(b'O'), num(b'S'));
            if size > 0 {
                all.get(offset..offset + size).ok_or("EINVAL:bad range")?.to_vec()
            } else {
                all.get(offset.min(all.len())..).unwrap_or(&[]).to_vec()
            }
        }
        _ => return Err("EINVAL:this medium is not supported".into()),
    };

    if get(b'o') == Some("z") {
        let mut inflated = Vec::new();
        ZlibDecoder::new(&bytes[..])
            .take(MAX_BYTES as u64)
            .read_to_end(&mut inflated)
            .map_err(|_| "EINVAL:bad compressed data".to_string())?;
        bytes = inflated;
    }
    if bytes.is_empty() {
        return Err("ENODATA:no image data".into());
    }

    match num(b'f').max(if get(b'f').is_none() { 32 } else { 0 }) {
        100 => {
            if bytes.len() < 8 || &bytes[1..4] != b"PNG" {
                return Err("EBADPNG:not a PNG".into());
            }
            // The size is in the IHDR chunk, so the page does not need to wait to know it.
            let (w, h) = if bytes.len() >= 24 {
                (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()))
            } else {
                (0, 0)
            };
            Ok(Image { format: "png", width: w, height: h, bytes })
        }
        depth @ (24 | 32) => {
            let (w, h) = (num(b's'), num(b'v'));
            let per = if depth == 24 { 3 } else { 4 };
            if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(per)) != Some(bytes.len()) {
                return Err("EINVAL:the size does not match the data".into());
            }
            if depth == 24 {
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in bytes.chunks_exact(3) {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
                bytes = rgba;
            }
            Ok(Image { format: "rgba", width: w as u32, height: h as u32, bytes })
        }
        _ => Err("EINVAL:unsupported pixel format".into()),
    }
}

/// `a=T,f=100,...` into its keys.
fn parse_control(control: &[u8]) -> HashMap<u8, String> {
    let mut map = HashMap::new();
    for item in String::from_utf8_lossy(control).split(',') {
        if let Some((key, value)) = item.split_once('=') {
            if let Some(&k) = key.as_bytes().first() {
                map.insert(k, value.to_string());
            }
        }
    }
    map
}

/// Base64 decoder that skips what is not part of the alphabet and accepts missing padding.
fn base64(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in input {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Collect {
        data: Vec<u8>,
        frames: Vec<(String, Vec<u8>)>,
        replies: Vec<String>,
    }
    impl Sink for Collect {
        fn data(&mut self, bytes: &[u8]) {
            self.data.extend_from_slice(bytes);
        }
        fn frame(&mut self, header: String, payload: Vec<u8>) {
            self.frames.push((header, payload));
        }
        fn reply(&mut self, text: &str) {
            self.replies.push(text.to_string());
        }
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(base64(b"aGVsbG8="), b"hello");
        assert_eq!(base64(b"aGVsbG8"), b"hello");
    }

    #[test]
    fn text_passes_through_and_graphics_are_taken_out() {
        let mut f = Filter::new();
        let mut out = Collect::default();
        f.feed(b"hello \x1b[31mred\x1b[0m \x1b_Ga=T,f=32,s=1,v=1,i=7,c=2,r=1;/wAA/w==\x1b\\x", &mut out);
        assert_eq!(String::from_utf8_lossy(&out.data), "hello \x1b[31mred\x1b[0m x");
        assert_eq!(out.frames.len(), 1);
        assert_eq!(out.frames[0].1, vec![255, 0, 0, 255]);
        assert!(out.frames[0].0.contains("\"a\":\"T\""));
        assert!(out.frames[0].0.contains("\"c\":2"));
        assert_eq!(out.replies, vec!["\x1b_Gi=7;OK\x1b\\".to_string()]);
    }

    #[test]
    fn chunks_and_split_reads_are_put_together() {
        let mut f = Filter::new();
        let mut out = Collect::default();
        // One image in two chunks, and the reads cut inside the ESC and inside the APC.
        f.feed(b"a\x1b_Ga=t,f=32,s=1,v=1,i=9,m=1;/wAA\x1b", &mut out);
        f.feed(b"\\\x1b_Gm=0;/w==\x1b", &mut out);
        f.feed(b"\\b", &mut out);
        assert_eq!(out.data, b"ab");
        assert_eq!(out.frames.len(), 1);
        assert_eq!(out.frames[0].1, vec![255, 0, 0, 255]);
        assert_eq!(out.replies.len(), 1);
    }

    #[test]
    fn a_query_is_answered() {
        let mut f = Filter::new();
        let mut out = Collect::default();
        f.feed(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\", &mut out);
        assert_eq!(out.replies, vec!["\x1b_Gi=31;OK\x1b\\".to_string()]);
        assert!(out.frames.is_empty());
    }

    #[test]
    fn other_apc_is_passed_on() {
        let mut f = Filter::new();
        let mut out = Collect::default();
        f.feed(b"a\x1b_Xhello\x1b\\b", &mut out);
        assert_eq!(out.data, b"a\x1b_Xhello\x1b\\b");
    }
}
