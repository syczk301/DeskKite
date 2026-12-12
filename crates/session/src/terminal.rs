//! Client-side terminal model. No OS processes, network, clipboard, or durable history.
//! The caller binds a fresh instance to one authenticated transport. Never infer
//! terminal permission from a desktop session or from terminal output bytes.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::{
    num::NonZeroU16,
    time::{Duration, Instant},
};
use vt100::{Color, Parser};

const MAX_DATA: usize = 64 * 1024;
const HISTORY: usize = 512;
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    rows: NonZeroU16,
    cols: NonZeroU16,
}

impl Size {
    pub fn new(rows: u16, cols: u16) -> Option<Self> {
        if !(2..=100).contains(&rows) || !(8..=240).contains(&cols) {
            return None;
        }
        Some(Self {
            rows: NonZeroU16::new(rows)?,
            cols: NonZeroU16::new(cols)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Opening,
    Open,
    Denied,
    Expired,
    Closed,
    Error,
}

pub struct Terminal {
    peer: String,
    id: i32,
    size: Size,
    started: Instant,
    phase: Phase,
    parser: Option<Parser>,
}

#[derive(Serialize, PartialEq, Eq, Debug, Clone, Copy)]
pub struct Style {
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}
#[derive(Serialize)]
pub struct Run {
    pub col: u16,
    pub width: u16,
    pub text: String,
    pub style: Style,
}
#[derive(Serialize)]
pub struct Screen {
    pub rows: Vec<Vec<Run>>,
    pub cols: u16,
    pub cursor: Option<(u16, u16)>,
    pub history: usize,
    pub offset: usize,
}

fn rgb(color: Color, default: u32) -> u32 {
    const PALETTE: [u32; 16] = [
        0x171a22, 0xed717b, 0x88c772, 0xe7bd68, 0x6da7f5, 0xc88bed, 0x5ac2cc, 0xd9dfe9, 0x737e91,
        0xff9297, 0xb2e79b, 0xffd88a, 0x99c5ff, 0xe8aeff, 0x86e1e8, 0xffffff,
    ];
    let pack = |r: u8, g: u8, b: u8| u32::from_be_bytes([0, r, g, b]);
    match color {
        Color::Default => default,
        Color::Rgb(r, g, b) => pack(r, g, b),
        Color::Idx(i @ 0..=15) => PALETTE[i as usize],
        Color::Idx(i @ 16..=231) => {
            let cube = |n: u8| [0, 95, 135, 175, 215, 255][n as usize];
            let n = i - 16;
            pack(cube(n / 36), cube(n / 6 % 6), cube(n % 6))
        }
        Color::Idx(i) => {
            let n = 8 + (i - 232) * 10;
            pack(n, n, n)
        }
    }
}

fn printable(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

impl Screen {
    fn render(s: &vt100::Screen) -> Self {
        let (h, w) = s.size();
        let (row, col) = s.cursor_position();
        let cursor = (!s.hide_cursor() && s.scrollback() == 0)
            .then_some((row.min(h.get() - 1), col.min(w.get() - 1)));
        let mut rows = Vec::with_capacity(h.get() as usize);
        for y in 0..h.get() {
            let mut line: Vec<Run> = Vec::new();
            for x in 0..w.get() {
                let Some(c) = s.cell(y, x) else { continue };
                if c.is_wide_continuation() {
                    continue;
                }
                let mut fg = rgb(c.fgcolor(), 0xe2e7ef);
                let mut bg = rgb(c.bgcolor(), 0x11151d);
                if c.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if c.contents().is_empty() && bg == 0x11151d && !c.underline() {
                    continue;
                }
                let style = Style {
                    fg,
                    bg,
                    bold: c.bold(),
                    italic: c.italic(),
                    underline: c.underline(),
                };
                if !line
                    .last()
                    .is_some_and(|r| r.style == style && r.col + r.width == x)
                {
                    line.push(Run {
                        col: x,
                        width: 0,
                        text: String::new(),
                        style,
                    });
                }
                let run = line.last_mut().unwrap();
                let width = if c.is_wide() { 2 } else { 1 };
                run.width += width.min(w.get() - x);
                let bytes = run.text.len();
                run.text
                    .extend(c.contents().chars().filter(|c| printable(*c)));
                if run.text.len() == bytes {
                    run.text.push(' ')
                }
            }
            rows.push(line);
        }
        Self {
            rows,
            cols: w.get(),
            cursor,
            history: s.scrollback_len(),
            offset: s.scrollback(),
        }
    }
}

impl Terminal {
    pub fn request(peer: &str, id: i32, size: Size, now: Instant) -> Option<Self> {
        if peer.len() != 10 || !peer.bytes().all(|b| b.is_ascii_digit()) || id <= 0 {
            return None;
        }
        Some(Self {
            peer: peer.to_owned(),
            id,
            size,
            started: now,
            phase: Phase::Waiting,
            parser: None,
        })
    }
    pub fn peer(&self) -> &str {
        &self.peer
    }
    pub fn number(&self) -> i32 {
        self.id
    }
    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Opening | Phase::Open)
    }
    pub fn interrupt(&mut self) {
        if self.active() {
            self.finish(Phase::Error);
        }
    }
    /// Called only with events read from the dedicated, authenticated channel.
    /// A stopped or stale channel cannot revive a cleared terminal.
    pub fn transport(&mut self, peer: &str, event: &Value, now: Instant) -> bool {
        if peer != self.peer
            || event["terminal_id"] != self.id
            || self.expire(now)
            || !self.active()
        {
            return false;
        }
        match event["name"].as_str() {
            Some("terminal_grant") => self.decision(peer, self.id, true, now),
            Some("terminal_response") => self.response(peer, event, now),
            Some("terminal_end") => {
                self.finish(match event["reason"].as_str() {
                    Some("closed") => Phase::Closed,
                    Some("denied") => Phase::Denied,
                    Some("expired") => Phase::Expired,
                    _ => Phase::Error,
                });
                true
            }
            _ => false,
        }
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn matches(&self, peer: &str, id: i32) -> bool {
        self.id == id && self.peer == peer
    }
    fn finish(&mut self, phase: Phase) {
        self.parser = None;
        self.phase = phase;
    }
    pub fn close(&mut self) {
        self.finish(Phase::Closed)
    }
    pub fn expire(&mut self, now: Instant) -> bool {
        if matches!(self.phase, Phase::Waiting | Phase::Opening)
            && now.saturating_duration_since(self.started) >= OPEN_TIMEOUT
        {
            self.finish(Phase::Expired);
            return true;
        }
        false
    }
    /// Only for a dedicated terminal authorization decision on the same channel.
    /// An 'opened' event by itself cannot approve a request.
    pub fn decision(&mut self, peer: &str, id: i32, granted: bool, now: Instant) -> bool {
        if !self.matches(peer, id) || self.expire(now) {
            return false;
        }
        if !granted && matches!(self.phase, Phase::Waiting | Phase::Opening | Phase::Open) {
            self.finish(Phase::Denied);
            return true;
        }
        if self.phase != Phase::Waiting {
            return false;
        }
        self.phase = Phase::Opening;
        true
    }
    /// Consume the existing terminal_response schema. Stale messages do not
    /// belong to this terminal. Malformed data from its own channel is fatal.
    pub fn response(&mut self, peer: &str, event: &Value, now: Instant) -> bool {
        if event["name"] != "terminal_response"
            || peer != self.peer
            || event["terminal_id"].as_i64() != Some(i64::from(self.id))
            || self.expire(now)
            || !matches!(self.phase, Phase::Opening | Phase::Open)
        {
            return false;
        }
        match event["type"].as_str() {
            Some("opened") if self.phase == Phase::Opening => {
                if event["success"] != true || event["replay_terminal_output"] == true {
                    self.finish(Phase::Error);
                } else {
                    self.parser = Some(Parser::new(self.size.rows, self.size.cols, HISTORY));
                    self.phase = Phase::Open;
                }
            }
            Some("data") if self.phase == Phase::Open => {
                let data = event["data"]
                    .as_str()
                    .filter(|s| s.len() <= MAX_DATA.div_ceil(3) * 4)
                    .and_then(|s| STANDARD.decode(s).ok())
                    .filter(|v| v.len() <= MAX_DATA);
                let Some(bytes) = data else {
                    self.finish(Phase::Error);
                    return true;
                };
                let parser = self.parser.as_mut().unwrap();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parser.process(&bytes)))
                    .is_err()
                {
                    self.finish(Phase::Error);
                }
            }
            Some("closed") => self.close(),
            Some("error") => self.finish(Phase::Error),
            _ => return false,
        }
        true
    }
    pub fn screen(&self) -> Option<Screen> {
        Some(Screen::render(self.parser.as_ref()?.screen()))
    }
    pub fn scroll_to(&mut self, offset: usize) -> bool {
        let Some(p) = self.parser.as_mut() else {
            return false;
        };
        p.screen_mut().set_scrollback(offset.min(HISTORY));
        true
    }
    pub fn resize(&mut self, size: Size) -> bool {
        let Some(p) = self.parser.as_mut() else {
            return false;
        };
        if self.size == size {
            return false;
        }
        p.set_size(size.rows, size.cols);
        self.size = size;
        true
    }
    /// No pasted line breaks, escapes, or implicit Return. Control keys are
    /// separate UI actions. Never echo input locally or retain it in the model.
    pub fn input(&self, key: &str, text: &str) -> Option<Vec<u8>> {
        let screen = self.parser.as_ref()?.screen();
        if screen.scrollback() != 0 {
            return None;
        }
        if key == "text" {
            return (!text.is_empty() && text.len() <= 4096 && text.chars().all(printable))
                .then(|| text.as_bytes().to_vec());
        }
        if !text.is_empty() {
            return None;
        }
        let cursor = |end: u8| {
            vec![
                27,
                if screen.application_cursor() {
                    b'O'
                } else {
                    b'['
                },
                end,
            ]
        };
        Some(match key {
            "enter" => vec![13],
            "backspace" => vec![127],
            "tab" => vec![9],
            "escape" => vec![27],
            "ctrl-c" => vec![3],
            "ctrl-d" => vec![4],
            "ctrl-l" => vec![12],
            "up" => cursor(b'A'),
            "down" => cursor(b'B'),
            "right" => cursor(b'C'),
            "left" => cursor(b'D'),
            "home" => cursor(b'H'),
            "end" => cursor(b'F'),
            "delete" => b"\x1b[3~".to_vec(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const PEER: &str = "1234567890";

    fn request(now: Instant) -> Terminal {
        Terminal::request(PEER, 7, Size::new(4, 20).unwrap(), now).unwrap()
    }
    fn opened() -> Value {
        json!({"name":"terminal_response","type":"opened","terminal_id":7,"success":true})
    }
    fn live(now: Instant) -> Terminal {
        let mut m = request(now);
        assert!(m.decision(PEER, 7, true, now));
        assert!(m.response(PEER, &opened(), now));
        m
    }
    fn feed(m: &mut Terminal, bytes: &[u8]) {
        let msg = json!({"name":"terminal_response","terminal_id":7,"type":"data","data":STANDARD.encode(bytes)});
        assert!(m.response(PEER, &msg, Instant::now()));
    }
    #[test]
    fn only_a_current_grant_and_matching_open_enable_input() {
        let now = Instant::now();
        let mut t = request(now);
        assert!(!t.response(PEER, &opened(), now));
        assert!(!t.decision(PEER, 8, true, now));
        assert!(!t.decision("1234567891", 7, true, now));
        assert!(t.input("text", "a").is_none());
        assert!(t.decision(PEER, 7, true, now));
        assert!(t.input("enter", "").is_none());
        let mut event = opened();
        event["terminal_id"] = json!(8);
        assert!(!t.response(PEER, &event, now));
        assert!(t.response(PEER, &opened(), now));
        assert_eq!(t.input("text", "汉字").unwrap(), "汉字".as_bytes());
        assert!(t.screen().unwrap().rows[0].is_empty());
        feed(&mut t, b"output");
        assert!(t.decision(PEER, 7, false, now));
        assert!(t.screen().is_none() && t.input("enter", "").is_none());
        assert!(!t.response(PEER, &opened(), now));
        assert_eq!(t.phase(), Phase::Denied);
    }
    #[test]
    fn refusal_timeout_and_closed_sessions_cannot_be_reopened() {
        let now = Instant::now();
        let mut t = request(now);
        assert!(t.decision(PEER, 7, false, now));
        assert!(!t.decision(PEER, 7, true, now));
        let mut t = request(now);
        assert!(!t.decision(PEER, 7, true, now + OPEN_TIMEOUT));
        assert_eq!(t.phase(), Phase::Expired);
        let mut t = request(now);
        assert!(t.decision(PEER, 7, true, now));
        assert!(!t.response(PEER, &opened(), now + OPEN_TIMEOUT));
        assert_eq!(t.phase(), Phase::Expired);
        let mut t = live(now);
        feed(&mut t, b"old text");
        assert!(t.response(
            PEER,
            &json!({"name":"terminal_response","type":"closed","terminal_id":7}),
            now
        ));
        assert!(t.screen().is_none());
        assert!(!t.decision(PEER, 7, true, now));
        assert!(!t.response(PEER, &opened(), now));
        assert!(t.input("up", "").is_none());
    }
    #[test]
    fn handles_packet_splits_wide_text_color_overwrite_and_erase() {
        let mut t = live(Instant::now());
        for byte in "\x1b[38;2;3;4;5m中文\x1b[0mA".as_bytes() {
            feed(&mut t, &[*byte]);
        }
        let s = t.screen().unwrap();
        assert_eq!(s.cursor, Some((0, 5)));
        let first = &s.rows[0][0];
        assert_eq!(
            (&*first.text, first.col, first.width, first.style.fg),
            ("中文", 0, 4, 0x030405)
        );
        assert_eq!(s.rows[0][1].col, 4);
        feed(&mut t, b"\r\x1b[2Kdone\r\nsecond");
        let s = t.screen().unwrap();
        assert_eq!(s.rows[0][0].text, "done");
        assert_eq!(s.rows[1][0].text, "second");
        assert_eq!(s.cursor, Some((1, 6)));
    }
    #[test]
    fn control_sequences_have_no_external_side_effects_and_text_is_not_a_key() {
        let mut t = live(Instant::now());
        feed(
            &mut t,
            b"\x1b]52;c;ZGF0YQ==\x07\x1b]0;untrusted\x07\x1b[?1h\x1b[?25l",
        );
        let screen = t.screen().unwrap();
        assert!(screen.cursor.is_none() && screen.rows.iter().all(Vec::is_empty));
        assert_eq!(t.input("left", "").unwrap(), b"\x1bOD");
        feed(&mut t, b"\x1b[?1l");
        assert_eq!(t.input("left", "").unwrap(), b"\x1b[D");
        assert_eq!(t.input("ctrl-c", "").unwrap(), [3]);
        for v in [
            "\n",
            "\r",
            "\x1b[2J",
            "a\u{202e}b",
            "\0",
            "\t",
            &"x".repeat(4097),
        ] {
            assert!(t.input("text", v).is_none());
        }
        assert!(t.input("enter", "a").is_none());
        assert!(t.input("unknown", "").is_none());
    }
    #[test]
    fn scrollback_is_bounded_and_typing_requires_visible_live_cursor_position() {
        assert!(Size::new(0, 80).is_none() && Size::new(100, 241).is_none());
        let mut t = live(Instant::now());
        feed(&mut t, &b"line\r\n".repeat(700));
        assert!(t.scroll_to(usize::MAX));
        let view = t.screen().unwrap();
        assert_eq!((view.history, view.offset), (HISTORY, HISTORY));
        assert!(view.cursor.is_none() && t.input("enter", "").is_none());
        t.scroll_to(0);
        assert!(t.input("enter", "").is_some());
        assert!(t.resize(Size::new(8, 25).unwrap()));
        assert_eq!(t.screen().unwrap().rows.len(), 8);
        assert_eq!(t.screen().unwrap().cols, 25);
        t.close();
        assert!(!t.resize(Size::new(5, 8).unwrap()) && !t.scroll_to(0));
    }
    #[test]
    fn invalid_or_oversized_frame_drops_screen_and_rejects_input() {
        let now = Instant::now();
        for data in ["$".to_owned(), STANDARD.encode(vec![b'A'; MAX_DATA + 1])] {
            let mut t = live(now);
            feed(&mut t, b"temporary");
            assert!(t.response(
                PEER,
                &json!({"name":"terminal_response","terminal_id":7,"type":"data","data":data}),
                now
            ));
            assert_eq!(t.phase(), Phase::Error);
            assert!(t.screen().is_none() && t.input("enter", "").is_none());
        }
    }

    #[test]
    fn transport_binds_grant_and_reassembled_output_to_one_peer_and_id() {
        let now = Instant::now();
        let mut m = request(now);
        let grant = json!({"name":"terminal_grant","terminal_id":7});
        assert!(!m.transport("9999999999", &grant, now));
        assert!(!m.transport(PEER, &opened(), now));
        assert!(m.transport(PEER, &grant, now));
        assert!(!m.transport(PEER, &grant, now));
        assert!(m.transport(PEER, &opened(), now));
        for data in ["5A==", "uA==", "rQ=="] {
            assert!(m.transport(
                PEER,
                &json!({"name":"terminal_response","type":"data","terminal_id":7,"data":data}),
                now
            ));
        }
        assert!(!m.transport(
            PEER,
            &json!({"name":"terminal_end","reason":"closed","terminal_id":8}),
            now
        ));
        assert_eq!(m.screen().unwrap().rows[0][0].text, "中");
    }
    #[test]
    fn end_events_are_final_before_and_after_open() {
        let now = Instant::now();
        for (reason, phase) in [
            ("denied", Phase::Denied),
            ("closed", Phase::Closed),
            ("expired", Phase::Expired),
            ("invalid", Phase::Error),
            ("overflow", Phase::Error),
            ("interrupted", Phase::Error),
        ] {
            for mut m in [request(now), live(now)] {
                assert!(m.transport(
                    PEER,
                    &json!({"name":"terminal_end","terminal_id":7,"reason":reason}),
                    now
                ));
                assert!(!m.active());
                assert!(m.screen().is_none());
                assert!(m.input("enter", "").is_none());
                assert!(!m.transport(PEER, &opened(), now));
                m.interrupt();
                assert_eq!(m.phase(), phase);
            }
        }
    }
}
