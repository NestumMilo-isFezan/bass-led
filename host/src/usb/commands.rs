//! `bass-led board ...`: detect, files, repl, install app, wipe --app.

use std::io::{IsTerminal, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde::Deserialize;
use serialport::SerialPort;

use super::firmware::{self, APP_FILES};
use super::port::{self, Candidate};
use super::raw_repl::RawRepl;
use super::wifi::WifiConfig;
use crate::board::{client, health};

type Repl = RawRepl<Box<dyn SerialPort>>;

/// Opens the board's port, stops the running app and enters the raw REPL.
fn connect(serial: Option<&str>) -> anyhow::Result<(Candidate, Repl)> {
    let found = port::find(serial)?;
    let mut repl = RawRepl::new(port::open(&found.path)?);
    repl.enter()?;
    Ok((found, repl))
}

fn port_label(c: &Candidate) -> String {
    match c.chip {
        Some(chip) => format!("{} ({chip})", c.path),
        None => c.path.clone(),
    }
}

/// Drops control characters from text the board sent.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// What `detect` learns from the board.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct BoardInfo {
    pub platform: String,
    pub mpy: String,
    pub machine: String,
    pub freq: u64,
    pub flash: Option<u64>,
    pub fs_total: Option<u64>,
    pub fs_free: Option<u64>,
    pub mem_free: u64,
    pub mac: String,
    /// [name, size, is_dir]
    pub files: Vec<(String, u64, bool)>,
    /// FW_VERSION in the board's main.py, if it is the bass-led app.
    pub fw: Option<String>,
}

impl BoardInfo {
    pub fn has(&self, name: &str) -> bool {
        self.files.iter().any(|(n, _, _)| n == name)
    }
}

/// Python run on the board by `detect`; prints one JSON line.
const DETECT_PY: &str = r#"
import sys, os, gc, json, machine
r = {'platform': sys.platform, 'mpy': '%d.%d.%d' % sys.implementation.version[:3],
     'machine': os.uname().machine, 'freq': machine.freq(), 'files': []}
try:
    import esp
    r['flash'] = esp.flash_size()
except Exception:
    pass
try:
    st = os.statvfs('/')
    r['fs_total'] = st[0] * st[2]
    r['fs_free'] = st[0] * st[3]
except Exception:
    pass
for n in os.listdir():
    try:
        s = os.stat(n)
        r['files'].append([n, s[6], s[0] & 0x4000 != 0])
    except Exception:
        pass
r['fw'] = None
try:
    for line in open('main.py'):
        if line.startswith('FW_VERSION'):
            r['fw'] = line.split('=', 1)[1].strip().strip('"\'')
            break
except OSError:
    pass
try:
    import network
    r['mac'] = ':'.join('%02x' % b for b in network.WLAN(network.STA_IF).config('mac'))
except Exception:
    pass
gc.collect()
r['mem_free'] = gc.mem_free()
print(json.dumps(r))
"#;

fn read_info(repl: &mut Repl) -> anyhow::Result<BoardInfo> {
    let out = repl.exec(DETECT_PY)?;
    let line = out.lines().last().unwrap_or_default();
    let mut info: BoardInfo =
        serde_json::from_str(line).context("could not read the board's answer")?;
    for f in &mut info.files {
        f.0 = clean(&f.0);
    }
    info.fw = info.fw.map(|v| clean(&v));
    Ok(info)
}

fn kb(bytes: u64) -> String {
    health::kilobytes(bytes)
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn detect(serial: Option<&str>) -> anyhow::Result<()> {
    let (found, mut repl) = connect(serial)?;
    let info = read_info(&mut repl);
    repl.restart()?; // put the app back the way it was
    let info = info?;

    let ours = firmware::version();
    println!("port       {}", port_label(&found));
    let flash = info
        .flash
        .map(|f| format!(" · flash {}", mb(f)))
        .unwrap_or_default();
    println!(
        "chip       {} · {} MHz{flash}",
        info.platform.to_uppercase(),
        info.freq / 1_000_000
    );
    println!("micropython {}  ({})", info.mpy, clean(&info.machine));
    match &info.fw {
        Some(v) if *v == ours => println!("app        bass-led {v} (up to date)"),
        Some(v) => println!(
            "app        bass-led {v}  · this host has {ours}: run `bass-led board install app`"
        ),
        None if info.has("main.py") => println!("app        main.py is not bass-led"),
        None => println!("app        not installed: run `bass-led board install app`"),
    }
    println!(
        "wifi       {}",
        if info.has("config.py") {
            "config.py present"
        } else {
            "no config.py (the app can't join Wi-Fi)"
        }
    );
    if let (Some(total), Some(free)) = (info.fs_total, info.fs_free) {
        println!(
            "storage    {} used of {} ({} free)",
            kb(total - free),
            kb(total),
            kb(free)
        );
    }
    println!("memory     {} free", kb(info.mem_free));
    if !info.mac.is_empty() {
        println!("mac        {}", clean(&info.mac));
    }
    Ok(())
}

pub fn files(serial: Option<&str>) -> anyhow::Result<()> {
    let (found, mut repl) = connect(serial)?;
    let info = read_info(&mut repl);
    repl.restart()?;
    let info = info?;
    println!("files on {}:", port_label(&found));
    if info.files.is_empty() {
        println!("  (none)");
    }
    for (name, size, is_dir) in &info.files {
        if *is_dir {
            println!("  {name}/");
        } else {
            println!("  {name:<20} {:>8}", kb(*size));
        }
    }
    if let Some(free) = info.fs_free {
        println!("{} free", kb(free));
    }
    Ok(())
}

/// Asks a yes/no question on the terminal; `yes` answers it in advance.
fn confirm(question: &str, yes: bool) -> anyhow::Result<bool> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("not asking without a terminal: add --yes to go ahead");
    }
    eprint!("{question} [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub fn install_app(serial: Option<&str>, yes: bool) -> anyhow::Result<()> {
    // Check the Wi-Fi details before touching the board.
    let cwd = std::env::current_dir()?;
    let wifi = WifiConfig::load(&cwd)?;
    let version = firmware::version();

    let (found, mut repl) = connect(serial)?;
    let info = match read_info(&mut repl) {
        Ok(i) => i,
        Err(e) => {
            repl.restart()?;
            return Err(e);
        }
    };
    println!("board      {}", port_label(&found));
    println!("installs   bass-led {version}: boot.py, main.py, config.py");
    println!(
        "wifi       {} (password set) · from {}",
        wifi.ssid, wifi.source
    );
    let replaced: Vec<String> = info
        .files
        .iter()
        .filter(|(n, _, _)| APP_FILES.contains(&n.as_str()))
        .map(|(n, size, _)| format!("{n} ({})", kb(*size)))
        .collect();
    if !replaced.is_empty() {
        println!("replaces   {}", replaced.join(", "));
    }
    if let Some(v) = &info.fw {
        println!("currently  bass-led {v}");
    }
    // Whatever the answer (or a failure to ask), the app must be running again.
    match confirm("Install?", yes) {
        Ok(true) => {}
        other => {
            repl.restart()?;
            other?;
            println!("nothing changed");
            return Ok(());
        }
    }

    for (name, data) in [
        ("boot.py", firmware::BOOT_PY.as_bytes()),
        ("main.py", firmware::MAIN_PY.as_bytes()),
        ("config.py", wifi.config_py().as_bytes()),
    ] {
        print!("writing    {name} … ");
        std::io::stdout().flush()?;
        repl.write_file(name, data)
            .with_context(|| format!("could not write {name}"))?;
        println!("ok");
    }
    repl.restart()?;
    println!("restarting the board …");

    let ip = wait_for_wifi(repl.into_inner(), Duration::from_secs(20))?;
    let addr = SocketAddr::new(IpAddr::V4(ip), wifi.udp_port);
    // main.py starts a moment after boot.py joins Wi-Fi, so ask a few times.
    let deadline = Instant::now() + Duration::from_secs(8);
    let answer = loop {
        match client::ask(addr, Duration::from_secs(1)) {
            Ok(h) => break Ok(h),
            Err(e) if Instant::now() >= deadline => break Err(e),
            Err(_) => thread::sleep(Duration::from_millis(250)),
        }
    };
    match answer {
        Ok(h) => println!(
            "done       bass-led {} answers at {ip}; run `bass-led` to drive it",
            h.fw
        ),
        Err(e) => println!(
            "installed, but {ip} did not answer a health check ({e:#}). Try `bass-led health` in a moment."
        ),
    }
    Ok(())
}

/// What boot.py has said so far.
#[derive(Debug, PartialEq, Eq)]
pub enum BootStatus {
    Starting,
    Connected(std::net::Ipv4Addr),
    WifiFailed,
}

/// Reads boot.py's messages. Only complete lines count, so an IP address
/// that is still arriving over serial is never cut short.
pub fn boot_status(text: &str) -> BootStatus {
    for line in text.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
        let line = line.trim();
        if let Some(ip) = line.strip_prefix("boot: connected, IP ")
            && let Ok(ip) = ip.trim().parse()
        {
            return BootStatus::Connected(ip);
        }
        if line.contains("Wi-Fi timeout") {
            return BootStatus::WifiFailed;
        }
    }
    BootStatus::Starting
}

/// Reads the board's start-up messages until boot.py reports its IP.
fn wait_for_wifi(
    mut port: Box<dyn SerialPort>,
    limit: Duration,
) -> anyhow::Result<std::net::Ipv4Addr> {
    let deadline = Instant::now() + limit;
    let mut text = String::new();
    let mut buf = [0u8; 256];
    while Instant::now() < deadline {
        match port.read(&mut buf) {
            Ok(n) => text.push_str(&String::from_utf8_lossy(&buf[..n])),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e).context("lost the connection to the board"),
        }
        match boot_status(&text) {
            BootStatus::Starting => {}
            BootStatus::Connected(ip) => {
                println!("wifi       connected, IP {ip}");
                return Ok(ip);
            }
            BootStatus::WifiFailed => bail!(
                "the board could not join Wi-Fi. Check WIFI_SSID / WIFI_PASSWORD, and that the \
                 network is 2.4 GHz (the ESP8266 can't use 5 GHz)"
            ),
        }
    }
    bail!(
        "the board did not report joining Wi-Fi within {} s",
        limit.as_secs()
    )
}

pub fn wipe_app(serial: Option<&str>, yes: bool) -> anyhow::Result<()> {
    let (found, mut repl) = connect(serial)?;
    let info = match read_info(&mut repl) {
        Ok(i) => i,
        Err(e) => {
            repl.restart()?;
            return Err(e);
        }
    };
    let present: Vec<&str> = APP_FILES.iter().copied().filter(|f| info.has(f)).collect();
    println!("board      {}", port_label(&found));
    if present.is_empty() {
        repl.restart()?;
        println!("nothing to delete: the bass-led app is not on the board");
        return Ok(());
    }
    println!("deletes    {}", present.join(", "));
    println!("keeps      MicroPython {} and any other files", info.mpy);
    if present.contains(&"config.py") {
        println!("note       config.py holds your Wi-Fi details; they go with it");
    }
    // Whatever the answer (or a failure to ask), the app must be running again.
    match confirm(
        "Delete these files? The LED stops until `bass-led board install app`.",
        yes,
    ) {
        Ok(true) => {}
        other => {
            repl.restart()?;
            other?;
            println!("nothing changed");
            return Ok(());
        }
    }
    for f in &present {
        repl.exec(&format!(
            "import os\nos.remove({})",
            super::raw_repl::py_str(f)
        ))
        .with_context(|| format!("could not delete {f}"))?;
        println!("deleted    {f}");
    }
    repl.restart()?;
    println!("done       the board now runs plain MicroPython");
    Ok(())
}

/// A live Python prompt on the board. Ctrl-] exits.
pub fn repl(serial: Option<&str>) -> anyhow::Result<()> {
    let found = port::find(serial)?;
    let port = port::open(&found.path)?;
    let mut reader = port
        .try_clone()
        .context("could not share the serial port")?;
    let mut writer = port;
    println!(
        "connected to {} · Ctrl-C stops the app, Ctrl-D restarts it, Ctrl-] exits",
        port_label(&found)
    );

    let done = Arc::new(AtomicBool::new(false));
    let done_reader = done.clone();
    let printer = thread::spawn(move || {
        let mut buf = [0u8; 256];
        let mut out = std::io::stdout();
        while !done_reader.load(Ordering::Relaxed) {
            match reader.read(&mut buf) {
                Ok(n) if n > 0 => {
                    let _ = out.write_all(&buf[..n]);
                    let _ = out.flush();
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(_) => break,
            }
        }
    });

    ratatui::crossterm::terminal::enable_raw_mode()?;
    let result = (|| -> anyhow::Result<()> {
        let mut stdin = std::io::stdin().lock();
        let mut buf = [0u8; 64];
        loop {
            let n = stdin.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            if let Some(i) = buf[..n].iter().position(|&b| b == 0x1d) {
                writer.write_all(&buf[..i])?;
                return Ok(());
            }
            writer.write_all(&buf[..n])?;
            writer.flush()?;
        }
    })();
    let _ = ratatui::crossterm::terminal::disable_raw_mode();
    done.store(true, Ordering::Relaxed);
    let _ = printer.join();
    println!();
    result
}
