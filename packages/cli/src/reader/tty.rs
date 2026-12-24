//! Keep one decoder for the entire Unix session. A terminal response or a
//! keystroke can straddle the end of the startup probe.
mod system;

use super::{Depth, Palette, ThemeMode, graphics};
use crossterm::event::{Event, KeyCode};
use std::{
    collections::VecDeque,
    io::{self, Write},
    time::{Duration, Instant},
};

pub(super) struct Input {
    pub graphics: bool,
    ready: VecDeque<Event>,
    session: system::Session,
}

impl Input {
    pub(super) fn open(mode: ThemeMode, depth: Depth) -> io::Result<Self> {
        let mut out = io::stdout().lock();
        let follow = mode == ThemeMode::Follow && depth != Depth::None;
        let mut input = Self {
            graphics: false,
            ready: VecDeque::new(),
            session: system::Session::start(&mut out, follow)?,
        };
        graphics::query(&mut out)?;
        // Primary device attributes end the batch even without color or image support.
        out.write_all(b"\x1b[c")?;
        out.flush()?;
        drop(out);

        let deadline = Instant::now() + Duration::from_millis(100);
        let mut bytes = [0; 4096];
        while Instant::now() < deadline {
            if !readable(deadline.saturating_duration_since(Instant::now()))? {
                // A signal can interrupt the wait before the deadline.
                continue;
            }
            let n = read(&mut bytes)?;
            if input
                .session
                .feed(&bytes[..n], &mut input.ready, &mut input.graphics)
                || !input.ready.is_empty()
            {
                break;
            }
        }
        Ok(input)
    }

    pub(super) fn palette(&mut self, mode: ThemeMode, depth: Depth) -> io::Result<Option<Palette>> {
        self.session.update(mode, depth, &mut io::stdout().lock())
    }

    pub(super) fn pending(&self) -> io::Result<bool> {
        if !self.ready.is_empty() {
            return Ok(true);
        }
        readable(Duration::ZERO)
    }

    pub(super) fn next(&mut self, wait: Duration) -> io::Result<Option<Event>> {
        if let Some(event) = self.ready.pop_front() {
            return Ok(Some(event));
        }
        if readable(self.session.wait(wait))? {
            let mut bytes = [0; 4096];
            let n = read(&mut bytes)?;
            self.session
                .feed(&bytes[..n], &mut self.ready, &mut self.graphics);
        }
        self.session.finish(&mut self.ready)?;
        Ok(self.ready.pop_front())
    }
}

fn readable(wait: Duration) -> io::Result<bool> {
    use rustix::{
        event::{PollFd, PollFlags, Timespec, poll},
        io::Errno,
        stdio::stdin,
    };
    let timeout = Timespec {
        tv_sec: wait.as_secs().cast_signed(),
        tv_nsec: wait.subsec_nanos().into(),
    };
    let input = stdin();
    match poll(&mut [PollFd::new(&input, PollFlags::IN)], Some(&timeout)) {
        Ok(n) => Ok(n > 0),
        Err(Errno::INTR) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn read(bytes: &mut [u8]) -> io::Result<usize> {
    match rustix::io::read(rustix::stdio::stdin(), bytes) {
        Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
        Ok(n) => Ok(n),
        Err(rustix::io::Errno::INTR) => Ok(0),
        Err(e) => Err(e.into()),
    }
}
