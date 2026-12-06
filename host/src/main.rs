use std::io::IsTerminal;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::{Parser, Subcommand};

use bass_led::audio::capture::{Capture, SAMPLE_RATE};
use bass_led::config::Settings;
use bass_led::engine::{self, Live};
use bass_led::net::sender::Sender;
use bass_led::tui::app::App;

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
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let settings = match cli.command {
        Some(Command::Run(s)) => s,
        None => cli.run,
    };
    settings.validate()?;
    run(settings)
}

fn run(settings: Settings) -> anyhow::Result<()> {
    let sender = Sender::new(&settings.host, settings.port)?;
    let settings = Arc::new(Mutex::new(settings));
    let live = Arc::new(Mutex::new(Live::default()));

    // ~2 s of buffers; if the engine falls behind, the newest audio is dropped.
    let (tx, rx) = sync_channel::<Vec<f32>>(64);
    let capture = Capture::start(tx)?;
    let engine = engine::spawn(
        rx,
        f64::from(SAMPLE_RATE),
        settings.clone(),
        live.clone(),
        sender,
    );

    if std::io::stdout().is_terminal() {
        App::new(settings, live.clone()).run()?;
    } else {
        // Piped output: one plain status line per second (stop with Ctrl-C).
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let l = live.lock().unwrap().clone();
            println!(
                "level {:3}  hits {}  sent {}  failed {}",
                l.level, l.total_hits, l.sent, l.failed
            );
            if engine.is_finished() {
                break;
            }
        }
    }

    drop(capture); // stops the stream, which closes the channel and ends the engine
    let l = live.lock().unwrap();
    println!(
        "bass-led: {} hits, {} packets sent{}",
        l.total_hits,
        l.sent,
        if l.failed > 0 {
            format!(", {} failed", l.failed)
        } else {
            String::new()
        }
    );
    Ok(())
}
