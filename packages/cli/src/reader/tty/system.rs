//! Decode terminal responses and user input on the same stream, including
//! responses that arrive after the startup deadline or a manual theme switch.
use super::*;
use crate::reader::{stop::RESET_THEME_REPORTS, theme::TerminalColors};
use ratatui_core::style::Color;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct Session {
    decoder: Decoder,
    resized: Arc<AtomicBool>,
    signal: signal_hook::SigId,
}

impl Drop for Session {
    fn drop(&mut self) {
        signal_hook::low_level::unregister(self.signal);
    }
}

fn query(out: &mut impl Write) -> io::Result<()> {
    out.write_all(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\")?;
    for i in 0..16 {
        write!(out, "\x1b]4;{i};?\x1b\\")?;
    }
    Ok(())
}

impl Session {
    pub(super) fn start(out: &mut impl Write, follow: bool) -> io::Result<Self> {
        let resized = Arc::new(AtomicBool::new(false));
        let signal = signal_hook::flag::register(signal_hook::consts::SIGWINCH, resized.clone())?;
        let session = Self {
            resized,
            signal,
            decoder: Decoder::default(),
        };
        if follow {
            // Ask for the previous setting before enabling appearance notifications.
            RESET_THEME_REPORTS.store(true, Ordering::Relaxed);
            out.write_all(b"\x1b[?2031$p\x1b[?2031h")?;
            query(out)?;
        }
        Ok(session)
    }

    pub(super) fn wait(&self, maximum: Duration) -> Duration {
        if self.resized.load(Ordering::Relaxed) {
            return Duration::ZERO;
        }
        let d = &self.decoder;
        [d.escape, d.refresh, d.repaint]
            .into_iter()
            .flatten()
            .min()
            .map_or(maximum, |at| {
                maximum.min(at.saturating_duration_since(Instant::now()))
            })
    }

    pub(super) fn finish(&mut self, ready: &mut VecDeque<Event>) -> io::Result<()> {
        if self.decoder.escape.is_some_and(|at| at <= Instant::now()) {
            self.decoder.escape = None;
            self.decoder.partial.clear();
            ready.push_back(Event::Key(KeyCode::Esc.into()));
        }
        if self.resized.swap(false, Ordering::Relaxed) {
            let (w, h) = crossterm::terminal::size()?;
            ready.push_back(Event::Resize(w, h));
        }
        Ok(())
    }

    pub(super) fn feed(
        &mut self,
        bytes: &[u8],
        ready: &mut VecDeque<Event>,
        graphics: &mut bool,
    ) -> bool {
        self.decoder.feed(bytes, ready, graphics, Instant::now())
    }

    pub(super) fn update(
        &mut self,
        mode: ThemeMode,
        depth: Depth,
        out: &mut impl Write,
    ) -> io::Result<Option<Palette>> {
        let d = &mut self.decoder;
        if mode != ThemeMode::Follow || depth == Depth::None {
            d.refresh = None;
            d.repaint = None;
            return Ok(None);
        }
        let now = Instant::now();
        if d.refresh.is_some_and(|at| at <= now) {
            d.refresh = None;
            d.repaint = None;
            d.colors = TerminalColors::default();
            query(out)?;
            out.flush()?;
        }
        if d.repaint.is_some_and(|at| at <= now) {
            d.repaint = None;
            return Ok(d.colors.palette(depth));
        }
        Ok(None)
    }
}

#[derive(Default)]
struct Decoder {
    partial: Vec<u8>,
    escape: Option<Instant>,
    colors: TerminalColors,
    refresh: Option<Instant>,
    repaint: Option<Instant>,
}

impl Decoder {
    /// Returns true at a device attributes reply. Always consume the whole
    /// read, since it can include the beginning of the next event.
    fn feed(
        &mut self,
        bytes: &[u8],
        ready: &mut VecDeque<Event>,
        graphics: &mut bool,
        now: Instant,
    ) -> bool {
        let mut attributes = false;
        for &byte in bytes {
            let buf = &mut self.partial;
            // An isolated Escape is a key. Once the introducer is known,
            // a split reply can span any number of poll intervals.
            if buf == b"\x1b" && byte == 0x1b {
                ready.push_back(Event::Key(KeyCode::Esc.into()));
                buf.clear();
            }
            // A truncated response must not eat the next response, arrow or
            // interrupt. Never inspect escapes inside a bracketed paste.
            if buf.starts_with(b"\x1b]") || buf.starts_with(b"\x1b_") || buf.starts_with(b"\x1b[?")
            {
                if byte == 3 || (byte == 0x1b && buf.starts_with(b"\x1b[?")) {
                    buf.clear();
                } else if buf.ends_with(b"\x1b") && byte != b'\\' {
                    buf.truncate(1);
                }
            }
            buf.push(byte);
            self.escape = None;
            match buf.as_slice() {
                b"\x1b" => {
                    self.escape = Some(now + Duration::from_millis(40));
                    continue;
                }
                [0x1b, b']' | b'_', ..] => {
                    let Some(frame) = buf
                        .strip_suffix(b"\x1b\\")
                        .or_else(|| buf.strip_suffix(b"\x07"))
                    else {
                        // Bound control strings without exposing the tail as input.
                        if buf.len() > 2048 {
                            buf.truncate(2);
                            buf.extend([0xff, byte]);
                        }
                        continue;
                    };
                    if frame[1] == b'_' {
                        *graphics |= frame.starts_with(b"\x1b_G") && frame.ends_with(b";OK");
                    } else if let Ok(body) = std::str::from_utf8(&frame[2..])
                        && self.colors.report(body)
                    {
                        // Collect the batch before repainting on a slow connection.
                        self.repaint = Some(now + Duration::from_millis(12));
                    }
                }
                [0x1b, b'[', b'?', ..] => {
                    if !(0x40..=0x7e).contains(&byte) {
                        if buf.len() > 128 {
                            buf.truncate(3);
                        }
                        continue;
                    }
                    match &buf[3..] {
                        b"997;1n" | b"997;2n" => {
                            self.refresh = Some(now + Duration::from_millis(35))
                        }
                        b"2031;1$y" | b"2031;3$y" => {
                            RESET_THEME_REPORTS.store(false, Ordering::Relaxed)
                        }
                        [params @ .., b'c']
                            if params.iter().all(|b| b.is_ascii_digit() || *b == b';') =>
                        {
                            attributes = true;
                            if self.repaint.is_some() {
                                self.repaint = Some(now);
                            }
                        }
                        _ => {}
                    }
                }
                // terminput converts one-based mouse coordinates by subtracting
                // one. Ignore out-of-window reports containing a zero.
                [0x1b, b'[', b'<' | b'0'..=b'9', .., b'M' | b'm']
                    if !buf.starts_with(b"\x1b[200~") && zero_coordinate(buf) => {}
                _ => {
                    // Keep bracketed paste opaque, even if the pasted text
                    // contains bytes that look exactly like a color reply.
                    match terminput::Event::parse_from(buf) {
                        Ok(None) if buf.len() < 256 || buf.starts_with(b"\x1b[200~") => continue,
                        Ok(Some(event)) => {
                            if let Ok(event) = terminput_crossterm::to_crossterm(event) {
                                ready.push_back(event);
                            }
                        }
                        _ => {}
                    }
                }
            }
            buf.clear();
        }
        attributes
    }
}

fn zero_coordinate(buf: &[u8]) -> bool {
    buf[..buf.len() - 1]
        .split(|&b| b == b';')
        .skip(1)
        .take(2)
        .any(|s| std::str::from_utf8(s).is_ok_and(|s| s.parse::<u16>() == Ok(0)))
}

impl TerminalColors {
    fn report(&mut self, body: &str) -> bool {
        let mut parts = body.split(';');
        let mut changed = false;
        let command = parts.next();
        loop {
            let slot = match command {
                Some("10") => &mut self.foreground,
                Some("11") => &mut self.background,
                Some("4") => {
                    let Some(index) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                        break;
                    };
                    let Some(slot) = self.ansi.get_mut(index) else {
                        break;
                    };
                    slot
                }
                _ => break,
            };
            if let Some(color) = parts.next().and_then(rgb) {
                changed |= *slot != Some(color);
                *slot = Some(color);
            }
            if command != Some("4") {
                break;
            }
        }
        changed
    }
}

fn rgb(value: &str) -> Option<Color> {
    // xterm accepts one to four hex digits per channel.
    let mut parts = value.strip_prefix("rgb:")?.split('/');
    let mut channel = || {
        let s = parts.next()?;
        if !(1..=4).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let max = (1 << (4 * s.len())) - 1;
        Some(((u32::from_str_radix(s, 16).ok()? * 255 + max / 2) / max) as u8)
    };
    let color = Color::Rgb(channel()?, channel()?, channel()?);
    parts.next().is_none().then_some(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    #[test]
    fn only_a_graphics_ok_enables_pictures_and_the_whole_read_is_decoded() {
        for (reply, supported) in [
            ("", false),
            ("\x1b_Gi=1;EINVAL: bad format\x1b\\", false),
            ("\x1b_Gi=1;OK\x1b\\", true),
        ] {
            let mut decoder = Decoder::default();
            let mut ready = VecDeque::new();
            let mut graphics = false;
            let bytes = format!("j{reply}\x1b[B\x1b[?62;2");
            assert!(!decoder.feed(bytes.as_bytes(), &mut ready, &mut graphics, Instant::now()));
            assert!(decoder.feed(b"2c\rq", &mut ready, &mut graphics, Instant::now()));
            assert_eq!(graphics, supported);
            assert_eq!(
                ready,
                [
                    KeyCode::Char('j'),
                    KeyCode::Down,
                    KeyCode::Enter,
                    KeyCode::Char('q')
                ]
                .map(|key| Event::Key(key.into()))
            );
        }
    }

    #[test]
    fn consecutive_escapes_in_one_read_are_separate_keys() {
        // A truncated device reply must also give way to the first Escape.
        for bytes in [&b"\x1b\x1b"[..], b"\x1b[?62;\x1b\x1b"] {
            let mut decoder = Decoder::default();
            let mut ready = VecDeque::new();
            decoder.feed(bytes, &mut ready, &mut false, Instant::now());
            assert_eq!(ready, [Event::Key(KeyCode::Esc.into())]);
            assert!(decoder.escape.is_some());
        }
    }

    #[test]
    fn a_new_line_key_is_not_plain_enter() {
        for (bytes, code, modifiers) in [
            (&b"\r"[..], KeyCode::Enter, KeyModifiers::NONE),
            (b"\x1b\r", KeyCode::Enter, KeyModifiers::ALT),
            (b"\n", KeyCode::Char('j'), KeyModifiers::CONTROL),
        ] {
            let mut ready = VecDeque::new();
            Decoder::default().feed(bytes, &mut ready, &mut false, Instant::now());
            assert_eq!(ready, [Event::Key(KeyEvent::new(code, modifiers))]);
        }
    }

    #[test]
    fn split_replies_preserve_keys_mouse_and_utf8() {
        let input = concat!(
            "j\x1b]11;rgb:1717/17/1414\x1b\\k\x1b[A",
            "\x1b]4;4;rgb:1/22/333;15;rgb:ffff/ffff/ffff\x07",
            "\x1b[<0;7;12M\x1b_Gi=1;OK\x1b\\\x1b[?62;4cπ\x1b[O",
        );
        for size in [1, 2, 7, input.len()] {
            let mut d = Decoder::default();
            let mut ready = VecDeque::new();
            let mut graphics = false;
            let mut attributes = false;
            for chunk in input.as_bytes().chunks(size) {
                attributes |= d.feed(chunk, &mut ready, &mut graphics, Instant::now());
            }
            assert!(graphics && attributes);
            assert_eq!(d.colors.background, Some(Color::Rgb(23, 23, 20)));
            assert_eq!(d.colors.ansi[4], Some(Color::Rgb(17, 34, 51)));
            assert_eq!(d.colors.ansi[15], Some(Color::Rgb(255, 255, 255)));
            let key = |code: KeyCode| Event::Key(code.into());
            assert_eq!(
                ready,
                [
                    key(KeyCode::Char('j')),
                    key(KeyCode::Char('k')),
                    key(KeyCode::Up),
                    Event::Mouse(MouseEvent {
                        kind: MouseEventKind::Down(MouseButton::Left),
                        column: 6,
                        row: 11,
                        modifiers: KeyModifiers::NONE,
                    }),
                    key(KeyCode::Char('π')),
                    Event::FocusLost,
                ]
            );
        }
    }

    #[test]
    fn paste_is_opaque_to_terminal_queries() {
        let mut d = Decoder::default();
        let mut ready = VecDeque::new();
        let mut graphics = false;
        let text = "π\x1b]11;rgb:f/f/f\x07\x1b[?997;1n\x1b_Gi=1;OK\x1b\\";
        let paste = format!("\x1b[200~{text}\x1b[201~");
        d.feed(paste.as_bytes(), &mut ready, &mut graphics, Instant::now());
        assert_eq!(ready, [Event::Paste(text.into())]);
        assert!(!graphics && d.refresh.is_none() && d.repaint.is_none());
        assert_eq!(d.colors, TerminalColors::default());
    }

    #[test]
    fn malformed_replies_do_not_type_or_block_the_next_event() {
        let mut d = Decoder::default();
        let mut ready = VecDeque::new();
        let mut graphics = false;
        let malformed = format!(
            "\x1b]11;{}\x07\x1b]4;16;rgb:f/f/f\x07\x1b]10;rgb:0/0/z\x07\
             \x1b[<0;0;1M\x1b[32;1;0M\x1b]11;rgb:0/0\x1b[B\x1b]11;\x03",
            "q".repeat(4096)
        );
        d.feed(
            malformed.as_bytes(),
            &mut ready,
            &mut graphics,
            Instant::now(),
        );
        assert_eq!(d.colors, TerminalColors::default());
        assert_eq!(
            ready,
            [
                Event::Key(KeyCode::Down.into()),
                Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
            ]
        );
    }
}
