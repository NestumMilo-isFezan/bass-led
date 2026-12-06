use std::io::IsTerminal;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};

use bass_led::audio::capture::SAMPLE_RATE;
use bass_led::board::client::{self, Found};
use bass_led::board::health::{self, Health};
use bass_led::board::monitor::{self, BoardStatus};
use bass_led::config::{AUTO, Settings};
use bass_led::engine::{self, Control, Live};
use bass_led::listen::Listener;
use bass_led::net::broadcast;
use bass_led::net::sender::Sender;
use bass_led::tui::app::App;
use bass_led::usb;

/// Pulse an ESP8266's LED to the bass of whatever your Mac is playing.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    run: Settings,
}

#[derive(Subcommand)]
enum Command {
    /// Show the live dashboard and drive the LED (the default)
    Run(Settings),
    /// Ask a board how it is doing (exits with 1 if it doesn't answer)
    Health(HealthArgs),
    /// List the bass-led boards on the local network
    Discover(DiscoverArgs),
    /// Manage the board over USB: detect, files, repl, install, wipe
    Board(BoardArgs),
}

#[derive(Args)]
struct BoardArgs {
    /// Serial port of the board (found automatically if left out)
    #[arg(long, global = true, value_name = "PATH")]
    serial: Option<String>,

    #[command(subcommand)]
    command: BoardCommand,
}

#[derive(Subcommand)]
enum BoardCommand {
    /// Show the chip, MicroPython version, app version and storage
    Detect,
    /// List the files on the board
    Files,
    /// Open a live Python prompt on the board (Ctrl-] exits)
    Repl,
    /// Put software on the board
    Install {
        #[command(subcommand)]
        what: InstallWhat,
    },
    /// Remove software from the board
    Wipe(WipeArgs),
}

#[derive(Subcommand)]
enum InstallWhat {
    /// The bass-led app: boot.py, main.py and config.py (Wi-Fi from env or .env)
    App {
        /// Don't ask before overwriting
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Args)]
struct WipeArgs {
    /// Delete the bass-led app (boot.py, main.py, config.py); MicroPython stays
    #[arg(long, required = true)]
    app: bool,

    /// Don't ask before deleting
    #[arg(long)]
    yes: bool,
}

#[derive(Args)]
struct HealthArgs {
    /// Board IP, or "auto" to ask every board that can be found
    #[arg(long, default_value = AUTO)]
    host: String,

    /// UDP port the board listens on
    #[arg(long, default_value_t = 4210)]
    port: u16,

    /// Print the board's raw JSON reply
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct DiscoverArgs {
    /// UDP port the boards listen on
    #[arg(long, default_value_t = 4210)]
    port: u16,

    /// Print the replies as JSON
    #[arg(long)]
    json: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Run(s)) => run(s),
        Some(Command::Health(a)) => health_cmd(a),
        Some(Command::Discover(a)) => discover_cmd(a),
        Some(Command::Board(a)) => board_cmd(a),
        None => run(cli.run),
    }
}

fn run(mut settings: Settings) -> anyhow::Result<()> {
    settings.validate()?;
    // With --host auto, start by sending to every board and look for the
    // board in the background; the TUI switches to it once found.
    let auto = settings.host == AUTO;
    if auto {
        settings.host = broadcast::every_board().to_string();
    }
    let tui = std::io::stdout().is_terminal();
    if auto && !tui {
        // Piped output has no TUI to search from, so search first.
        match client::discover(settings.port)?.as_slice() {
            [one] => settings.host = one.addr.ip().to_string(),
            [] => eprintln!("no board answered; sending to every board"),
            many => eprintln!(
                "{} boards answered; sending to all of them (pick one with --host)",
                many.len()
            ),
        }
    }

    let sender = Sender::new(&settings.host, settings.port)?;
    let settings = Arc::new(Mutex::new(settings));
    let live = Arc::new(Mutex::new(Live::default()));
    let board = Arc::new(Mutex::new(BoardStatus::default()));
    let control = Control::new();

    // ~2 s of buffers; if the engine falls behind, the newest audio is dropped.
    let (tx, rx) = sync_channel::<Vec<f32>>(64);
    let engine = engine::spawn(
        rx,
        f64::from(SAMPLE_RATE),
        settings.clone(),
        live.clone(),
        control.clone(),
        sender,
    );
    let monitor = monitor::spawn(
        settings.clone(),
        live.clone(),
        board.clone(),
        control.clone(),
    );
    let mut listener = Listener::new(tx, control.clone());

    let result = if tui {
        // A capture error (e.g. missing permission) is shown in the TUI, which
        // keeps running so you can fix it and press space to try again.
        if let Err(e) = listener.start() {
            live.lock().unwrap().message = Some(format!("{e:#}"));
        }
        let app = App::new(settings, live.clone(), listener, board);
        if auto { app.auto_find() } else { app }.run()
    } else {
        // Piped output: one plain status line per second (stop with Ctrl-C).
        listener.start()?;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let l = live.lock().unwrap().clone();
            let b = board.lock().unwrap().clone();
            println!(
                "level {:3}  hits {}  sent {}  failed {}  board {:?}",
                l.level, l.total_hits, l.sent, l.failed, b.state
            );
            if engine.is_finished() {
                break Ok(());
            }
        }
    };

    // Turn the LED off and let the threads finish; print nothing, so quitting
    // leaves the terminal exactly as it was.
    control.running.store(false, Ordering::Relaxed);
    let _ = engine.join();
    let _ = monitor.join();
    result
}

fn board_cmd(a: BoardArgs) -> anyhow::Result<()> {
    let serial = a.serial.as_deref();
    match a.command {
        BoardCommand::Detect => usb::commands::detect(serial),
        BoardCommand::Files => usb::commands::files(serial),
        BoardCommand::Repl => usb::commands::repl(serial),
        BoardCommand::Install {
            what: InstallWhat::App { yes },
        } => usb::commands::install_app(serial, yes),
        BoardCommand::Wipe(w) => {
            debug_assert!(w.app);
            usb::commands::wipe_app(serial, w.yes)
        }
    }
}

fn health_cmd(a: HealthArgs) -> anyhow::Result<()> {
    let boards: Vec<Found> = if a.host == AUTO {
        let found = client::discover(a.port)?;
        if found.is_empty() {
            bail!("no board answered; is it powered and on 2.4 GHz Wi-Fi?");
        }
        found
    } else {
        let ip: IpAddr = a
            .host
            .parse()
            .with_context(|| format!("not an IP address: {}", a.host))?;
        let addr = SocketAddr::new(ip, a.port);
        let health = client::ask(addr, Duration::from_secs(1))?;
        vec![Found { addr, health }]
    };

    if a.json {
        let replies: Vec<&Health> = boards.iter().map(|b| &b.health).collect();
        match replies.as_slice() {
            [one] => println!("{}", serde_json::to_string_pretty(one)?),
            many => println!("{}", serde_json::to_string_pretty(many)?),
        }
        return Ok(());
    }
    for (i, b) in boards.iter().enumerate() {
        if boards.len() > 1 {
            if i > 0 {
                println!();
            }
            println!("── {} ──", b.addr.ip());
        }
        for line in health::summary(&b.health) {
            println!("{line}");
        }
    }
    Ok(())
}

fn discover_cmd(a: DiscoverArgs) -> anyhow::Result<()> {
    let found = client::discover(a.port)?;
    if a.json {
        let replies: Vec<&Health> = found.iter().map(|b| &b.health).collect();
        println!("{}", serde_json::to_string_pretty(&replies)?);
        return Ok(());
    }
    if found.is_empty() {
        bail!("no board answered; is it powered and on 2.4 GHz Wi-Fi?");
    }
    println!(
        "{:<16} {:<18} {:<20} {:<9} MAC",
        "IP", "FIRMWARE", "SIGNAL", "UPTIME"
    );
    for f in &found {
        let h = &f.health;
        let fw = if h.is_bass_led() {
            format!("bass-led {}", h.fw)
        } else {
            "not bass-led".into()
        };
        let signal = match (h.rssi, h.signal()) {
            (Some(r), Some((n, word))) => format!("{r} dBm {:<4} {word}", health::bars(n)),
            _ => "–".into(),
        };
        println!(
            "{:<16} {:<18} {:<20} {:<9} {}",
            f.addr.ip(),
            fw,
            signal,
            health::duration(h.uptime_s),
            h.mac
        );
    }
    Ok(())
}
