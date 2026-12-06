use std::io::IsTerminal;
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::{Parser, Subcommand};

use bass_led::audio::capture::SAMPLE_RATE;
use bass_led::config::Settings;
use bass_led::engine::{self, Control, Live};
use bass_led::listen::Listener;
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
    let mut listener = Listener::new(tx, control.clone());

    let result = if std::io::stdout().is_terminal() {
        // A capture error (e.g. missing permission) is shown in the TUI, which
        // keeps running so you can fix it and press space to try again.
        if let Err(e) = listener.start() {
            live.lock().unwrap().message = Some(format!("{e:#}"));
        }
        App::new(settings, live.clone(), listener).run()
    } else {
        // Piped output: one plain status line per second (stop with Ctrl-C).
        listener.start()?;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let l = live.lock().unwrap().clone();
            println!(
                "level {:3}  hits {}  sent {}  failed {}",
                l.level, l.total_hits, l.sent, l.failed
            );
            if engine.is_finished() {
                break Ok(());
            }
        }
    };

    // Turn the LED off and let the engine finish; print nothing, so quitting
    // leaves the terminal exactly as it was.
    control.running.store(false, Ordering::Relaxed);
    let _ = engine.join();
    result
}
