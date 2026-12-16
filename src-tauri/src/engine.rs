//! The output of a shell turned into what the page draws: the terminal emulator of `vt` keeps
//! the screen, and after each read the page gets the lines that changed (frame `[2]`) and the
//! images of the kitty graphics protocol, anchored to the line they belong to (frame `[1]`).

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;

use serde_json::{json, Value};
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::{kitty, vt};

pub struct Engine {
    pub emu: vt::Emulator,
    channel: Channel<InvokeResponseBody>,
    writer: File,
    /// Size in pixels of each stored image, to know how many cells a placement covers.
    sizes: HashMap<i64, (u32, u32)>,
    pub open: bool,
}

impl Engine {
    pub fn new(channel: Channel<InvokeResponseBody>, writer: File, cols: usize, rows: usize, scrollback: usize, cell: (u32, u32)) -> Engine {
        let mut emu = vt::Emulator::new(cols, rows, scrollback);
        emu.term.version = env!("CARGO_PKG_VERSION").to_string();
        emu.term.set_cell_pixels(cell.0, cell.1);
        Engine { emu, channel, writer, sizes: HashMap::new(), open: true }
    }

    fn send(&mut self, frame: Vec<u8>) {
        if self.channel.send(InvokeResponseBody::Raw(frame)).is_err() {
            self.open = false;
        }
    }

    fn write_replies(&mut self) {
        let replies = self.emu.term.take_replies();
        if !replies.is_empty() {
            let _ = self.writer.write_all(&replies);
        }
    }

    /// Send what changed since the last time, and the answers the program is waiting for.
    pub fn flush(&mut self) {
        self.write_replies();
        if let Some(update) = self.emu.take_update() {
            let mut frame = Vec::with_capacity(update.len() + 1);
            frame.push(2);
            frame.extend_from_slice(&update);
            self.send(frame);
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize, cell: (u32, u32)) {
        self.emu.term.set_cell_pixels(cell.0, cell.1);
        self.emu.term.resize(cols, rows);
        self.flush();
    }

    fn image_frame(&mut self, header: &Value, payload: Vec<u8>) {
        let header = header.to_string();
        let mut frame = Vec::with_capacity(5 + header.len() + payload.len());
        frame.push(1);
        frame.extend_from_slice(&(header.len() as u32).to_be_bytes());
        frame.extend_from_slice(header.as_bytes());
        frame.extend_from_slice(&payload);
        self.send(frame);
    }

    /// Anchor a placement where the cursor is, work out the cells it covers and move the
    /// cursor past it, as kitty does unless the program asks it not to (`C=1`).
    fn place(&mut self, header: &mut Value, id: i64) {
        let (line, col, alt) = self.emu.term.anchor();
        let (w, h) = self.sizes.get(&id).copied().unwrap_or((0, 0));
        let num = |k: &str| header.get(k).and_then(Value::as_i64).unwrap_or(0).max(0) as f64;
        let (x, y, sw, sh) = (num("x"), num("y"), num("sw"), num("sh"));
        let sw = if sw > 0.0 { sw } else { (w as f64 - x).max(1.0) };
        let sh = if sh > 0.0 { sh } else { (h as f64 - y).max(1.0) };
        let (cw, ch) = self.emu.term.cell_pixels();
        let (cw, ch) = (cw.max(1) as f64, ch.max(1) as f64);
        let (mut cols, mut rows) = (num("c"), num("r"));
        if cols == 0.0 && rows == 0.0 {
            cols = (sw / cw).ceil().max(1.0);
            rows = (sh / ch).ceil().max(1.0);
        } else if cols == 0.0 {
            cols = ((rows * ch * sw / sh) / cw).ceil().max(1.0);
        } else if rows == 0.0 {
            rows = ((cols * cw * sh / sw) / ch).ceil().max(1.0);
        }
        let map = header.as_object_mut().unwrap();
        map.insert("line".into(), line.into());
        map.insert("col".into(), col.into());
        map.insert("alt".into(), alt.into());
        map.insert("cols".into(), (cols as u64).into());
        map.insert("rows".into(), (rows as u64).into());
        let keep_cursor = header.get("C").and_then(Value::as_i64).unwrap_or(0) == 1;
        if !keep_cursor {
            let mut moves = "\n".repeat(rows as usize - 1);
            moves.push_str(&format!("\x1b[{}C", cols as usize));
            self.emu.feed(moves.as_bytes());
        }
    }
}

impl kitty::Sink for Engine {
    fn data(&mut self, bytes: &[u8]) {
        self.emu.feed(bytes);
        if let Some(alt) = self.emu.term.take_images_cleared() {
            // The text before the clear is sent first, so the page keeps the same order.
            self.flush();
            self.image_frame(&json!({ "a": "d", "d": "a", "alt": alt }), Vec::new());
        }
    }

    fn frame(&mut self, header: String, payload: Vec<u8>) {
        self.flush();
        let Ok(mut header) = serde_json::from_str::<Value>(&header) else { return };
        let action = header.get("a").and_then(Value::as_str).unwrap_or("").to_string();
        let id = header.get("i").and_then(Value::as_i64).unwrap_or(0);
        if action == "t" || action == "T" {
            let w = header.get("w").and_then(Value::as_u64).unwrap_or(0) as u32;
            let h = header.get("h").and_then(Value::as_u64).unwrap_or(0) as u32;
            if self.sizes.len() > 4096 {
                self.sizes.clear();
            }
            self.sizes.insert(id, (w, h));
        }
        if action == "T" || action == "p" {
            self.place(&mut header, id);
        } else if action == "d" {
            let alt = self.emu.term.is_alt();
            header.as_object_mut().unwrap().insert("alt".into(), alt.into());
        }
        self.image_frame(&header, payload);
    }

    fn reply(&mut self, text: &str) {
        let _ = self.writer.write_all(text.as_bytes());
    }
}
