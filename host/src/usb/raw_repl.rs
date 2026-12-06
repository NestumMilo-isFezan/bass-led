//! MicroPython's raw REPL: a machine-friendly mode of the board's Python
//! prompt (the same one `mpremote` uses).
//!
//! Ctrl-A enters it; code is sent, Ctrl-D runs it, and the board answers
//! `OK`, the output, `\x04`, any error, `\x04` and the `>` prompt.
//! Ctrl-B leaves it, and Ctrl-D at the normal prompt restarts the app.

use std::io::{ErrorKind, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};

const CTRL_A: u8 = 0x01;
const CTRL_B: u8 = 0x02;
const CTRL_C: u8 = 0x03;
const CTRL_D: u8 = 0x04;
const RAW_BANNER: &[u8] = b"raw REPL; CTRL-B to exit\r\n>";
/// Bytes of file data sent per command; small enough for the ESP8266's input buffer.
const FILE_CHUNK: usize = 192;

/// A Python error raised on the board.
#[derive(Debug)]
pub struct PythonError(pub String);

impl std::fmt::Display for PythonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the board reported an error:\n{}", self.0.trim_end())
    }
}

impl std::error::Error for PythonError {}

pub struct RawRepl<T: Read + Write> {
    io: T,
    /// How long to wait for the board to answer one step.
    pub timeout: Duration,
    /// Pause between written chunks, so the board's input buffer keeps up.
    pub pace: Duration,
    /// How long `enter` keeps trying while the board starts up.
    pub boot_wait: Duration,
}

impl<T: Read + Write> RawRepl<T> {
    pub fn new(io: T) -> RawRepl<T> {
        RawRepl {
            io,
            timeout: Duration::from_secs(5),
            pace: Duration::from_millis(10),
            boot_wait: Duration::from_secs(10),
        }
    }

    pub fn into_inner(self) -> T {
        self.io
    }

    /// Stops whatever runs on the board (Ctrl-C) and enters the raw REPL.
    /// Keys sent while the board is still starting up can get lost, so this
    /// tries again every second until `boot_wait` runs out.
    pub fn enter(&mut self) -> anyhow::Result<()> {
        let deadline = Instant::now() + self.boot_wait;
        let per_try = self.timeout.min(Duration::from_secs(1));
        loop {
            self.io.write_all(&[b'\r', CTRL_C, CTRL_C])?;
            self.io.flush()?;
            thread::sleep(Duration::from_millis(100));
            self.io.write_all(&[b'\r', CTRL_A])?;
            self.io.flush()?;
            match self.read_until_within(RAW_BANNER, per_try) {
                Ok(_) => {
                    // An earlier try's Ctrl-A may still print a second banner.
                    self.drain(Duration::from_millis(100), Duration::from_secs(1));
                    return Ok(());
                }
                Err(e) if Instant::now() >= deadline => {
                    return Err(e).context(
                        "the board did not answer. Is MicroPython installed? \
                         (bass-led board install micropython)",
                    );
                }
                Err(_) => {}
            }
        }
    }

    /// Runs Python code and returns what it printed. A Python error becomes
    /// a `PythonError`.
    pub fn exec(&mut self, code: &str) -> anyhow::Result<String> {
        for chunk in code.as_bytes().chunks(256) {
            self.io.write_all(chunk)?;
            self.io.flush()?;
            thread::sleep(self.pace);
        }
        self.io.write_all(&[CTRL_D])?;
        self.io.flush()?;
        let ok = self.read_exact_n(2)?;
        if ok != b"OK" {
            bail!(
                "unexpected answer from the board: {:?}",
                String::from_utf8_lossy(&ok)
            );
        }
        let out = strip(self.read_until(&[CTRL_D])?);
        let err = strip(self.read_until(&[CTRL_D])?);
        self.read_until(b">")?;
        if !err.is_empty() {
            return Err(PythonError(String::from_utf8_lossy(&err).into_owned()).into());
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// Writes a file on the board in small pieces.
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> anyhow::Result<()> {
        self.exec(&format!("f=open({},'wb')\nw=f.write", py_str(path)))?;
        for chunk in data.chunks(FILE_CHUNK) {
            self.exec(&format!("w({})", py_bytes(chunk)))?;
        }
        self.exec("f.close()")?;
        let size = self.exec(&format!("import os\nprint(os.stat({})[6])", py_str(path)))?;
        if size.trim() != data.len().to_string() {
            bail!(
                "{path} on the board has {} bytes, expected {}",
                size.trim(),
                data.len()
            );
        }
        Ok(())
    }

    /// Leaves the raw REPL and restarts the app (boot.py, then main.py).
    pub fn restart(&mut self) -> anyhow::Result<()> {
        self.io.write_all(&[b'\r', CTRL_B])?;
        self.io.flush()?;
        thread::sleep(Duration::from_millis(50));
        self.io.write_all(&[CTRL_D])?;
        self.io.flush()?;
        Ok(())
    }

    /// Throws away input until the board has been quiet for `quiet`
    /// (or `max` has passed).
    fn drain(&mut self, quiet: Duration, max: Duration) {
        let end = Instant::now() + max;
        let mut last = Instant::now();
        let mut buf = [0u8; 64];
        while Instant::now() < end && last.elapsed() < quiet {
            match self.io.read(&mut buf) {
                Ok(n) if n > 0 => last = Instant::now(),
                Ok(_) => thread::sleep(Duration::from_millis(5)),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(_) => return,
            }
        }
    }

    /// Reads until `marker`, returning everything before it.
    fn read_until(&mut self, marker: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.read_until_within(marker, self.timeout)
    }

    fn read_until_within(&mut self, marker: &[u8], limit: Duration) -> anyhow::Result<Vec<u8>> {
        let deadline = Instant::now() + limit;
        let mut got = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            if got.ends_with(marker) {
                got.truncate(got.len() - marker.len());
                return Ok(got);
            }
            if Instant::now() > deadline {
                bail!(
                    "timed out waiting for the board (last output: {:?})",
                    String::from_utf8_lossy(&got[got.len().saturating_sub(80)..])
                );
            }
            match self.io.read(&mut byte) {
                Ok(1) => got.push(byte[0]),
                Ok(_) => thread::sleep(Duration::from_millis(5)),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(e) => return Err(e).context("lost the connection to the board"),
            }
        }
    }

    fn read_exact_n(&mut self, n: usize) -> anyhow::Result<Vec<u8>> {
        let deadline = Instant::now() + self.timeout;
        let mut got = Vec::new();
        let mut byte = [0u8; 1];
        while got.len() < n {
            if Instant::now() > deadline {
                bail!("timed out waiting for the board");
            }
            match self.io.read(&mut byte) {
                Ok(1) => got.push(byte[0]),
                Ok(_) => thread::sleep(Duration::from_millis(5)),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(e) => return Err(e).context("lost the connection to the board"),
            }
        }
        Ok(got)
    }
}

fn strip(mut v: Vec<u8>) -> Vec<u8> {
    while v.last().is_some_and(|b| b.is_ascii_whitespace()) {
        v.pop();
    }
    v
}

/// A Python string literal for `s`. Non-ASCII text is kept as UTF-8, which
/// MicroPython reads fine; quotes, backslashes and control characters are escaped.
pub fn py_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// A Python bytes literal for `data`.
pub fn py_bytes(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() + 3);
    out.push_str("b'");
    for &b in data {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\'' => out.push_str("\\'"),
            b'\n' => out.push_str("\\n"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push('\'');
    out
}
