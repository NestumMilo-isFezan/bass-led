//! Layout: sidebar menu on the left, the selected screen on the right,
//! a message line and context-sensitive key help at the bottom.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Bar, BarChart, Block, Clear, Gauge, List, ListItem, Paragraph, Sparkline, SparklineBar,
};

use super::app::{App, Focus, Screen};
use super::settings::Field;
use crate::audio::capture::SAMPLE_RATE;
use crate::board::health::{self, Health};
use crate::board::monitor::State;
use crate::config::Settings;
use crate::dsp::spectrum::BARS_HZ;
use crate::engine::Live;

const ACCENT: Color = Color::Cyan;
const HIT: Color = Color::Yellow;
const SIDEBAR_WIDTH: u16 = 24;

pub fn render(frame: &mut Frame, app: &mut App) {
    let live = app.live.lock().unwrap().clone();
    let s = app.settings.lock().unwrap().clone();

    let [body, message, footer] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let [sidebar, main] =
        Layout::horizontal([Constraint::Length(SIDEBAR_WIDTH), Constraint::Fill(1)]).areas(body);

    render_sidebar(frame, sidebar, app, &live, &s);
    match app.screen() {
        Screen::Dashboard => render_dashboard(frame, main, &live, &s),
        Screen::Listen => render_listen(frame, main, app, &live),
        Screen::Capture => render_settings(frame, main, app, &s, " Capture "),
        Screen::Board => render_board(frame, main, app, &s),
    }

    if let Some(note) = &app.notice {
        frame.render_widget(Paragraph::new(format!(" {note}")).fg(HIT), message);
    } else if let Some(msg) = &live.message {
        frame.render_widget(Paragraph::new(format!(" {msg}")).red(), message);
    }
    frame.render_widget(Paragraph::new(key_help(app)), footer);
}

fn key_help(app: &App) -> Line<'static> {
    let keys: &[(&str, &str)] = if app.picker.is_some() {
        &[
            ("↑↓", "select"),
            ("enter", "use this board"),
            ("esc", "cancel"),
        ]
    } else if app.editing.is_some() {
        &[
            ("0-9 .", "type"),
            ("⌫", "delete"),
            ("enter", "apply"),
            ("esc", "cancel"),
        ]
    } else if app.focus == Focus::Screen {
        &[
            ("↑↓", "select"),
            ("←→", "adjust"),
            ("enter", "type"),
            ("r", "reset"),
            ("esc", "menu"),
            ("space", "listen"),
            ("q", "quit"),
        ]
    } else if app.screen() == Screen::Listen {
        &[
            ("↑↓", "menu"),
            ("enter/space", "start/stop"),
            ("1-4", "jump"),
            ("q", "quit"),
        ]
    } else if app.screen().fields().is_empty() {
        &[
            ("↑↓", "menu"),
            ("space", "listen"),
            ("1-4", "jump"),
            ("q", "quit"),
        ]
    } else {
        &[
            ("↑↓", "menu"),
            ("tab", "edit"),
            ("space", "listen"),
            ("1-4", "jump"),
            ("q", "quit"),
        ]
    };
    let mut spans = Vec::new();
    for (key, what) in keys {
        spans.push(format!(" {key}").bold());
        spans.push(format!(" {what} ").dark_gray());
    }
    Line::from(spans)
}

fn panel(title: &str, focused: bool) -> Block<'static> {
    let block = Block::bordered().title(title.to_string().bold());
    if focused {
        block.border_style(Style::new().fg(ACCENT))
    } else {
        block
    }
}

fn render_sidebar(frame: &mut Frame, area: Rect, app: &mut App, live: &Live, s: &Settings) {
    let block = panel(" bass-led ", app.focus == Focus::Menu);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [menu, status] = Layout::vertical([
        Constraint::Length(Screen::ALL.len() as u16),
        Constraint::Fill(1),
    ])
    .areas(inner);

    let items: Vec<ListItem> = Screen::ALL
        .iter()
        .enumerate()
        .map(|(i, screen)| {
            let label: Line = match screen {
                Screen::Dashboard => "Dashboard".into(),
                Screen::Listen if app.listener.is_on() => {
                    Line::from(vec!["● ".green(), "Listening".into()])
                }
                Screen::Listen => Line::from(vec!["○ ".dark_gray(), "Stopped".into()]),
                Screen::Capture => "Capture".into(),
                Screen::Board => "Board".into(),
            };
            let mut spans = vec![format!("{} ", i + 1).dark_gray()];
            spans.extend(label.spans);
            ListItem::new(Line::from(spans))
        })
        .collect();
    let highlight = if app.focus == Focus::Menu {
        Style::new().add_modifier(Modifier::BOLD).fg(HIT)
    } else {
        Style::new().add_modifier(Modifier::BOLD)
    };
    let list = List::new(items)
        .highlight_symbol("▸ ")
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always)
        .highlight_style(highlight);
    frame.render_stateful_widget(list, menu, &mut app.menu);

    let board = app.board.lock().unwrap().clone();
    let mut lines = vec![Line::raw(""), Line::from(" board".dark_gray())];
    lines.push(match board.state {
        State::Broadcast => Line::from(" ◌ every board").fg(ACCENT),
        State::Checking => Line::from(" ○ checking…").dark_gray(),
        State::Offline => Line::from(vec![
            " ● offline".red(),
            board
                .last_reply
                .map(|t| format!(" {}", health::duration(t.elapsed().as_secs())))
                .unwrap_or_default()
                .dark_gray(),
        ]),
        State::Online => match &board.health {
            Some(h) if !h.is_bass_led() => Line::from(" ● not bass-led").fg(HIT),
            Some(h) => Line::from(vec![
                " ● online".green(),
                format!("  fw {}", h.fw).dark_gray(),
            ]),
            None => Line::from(" ● online").green(),
        },
    });
    lines.push(Line::raw(format!(" {}", s.host)));
    if let Some(line) = board.health.as_ref().and_then(signal_line)
        && board.state == State::Online
    {
        lines.push(line);
    }
    if let Some(d) = board.delivered.filter(|_| board.state == State::Online) {
        lines.push(delivered_line(d));
    }
    if live.failed > 0 {
        lines.push(
            Line::from(format!(
                " ● {}",
                live.last_error.as_deref().unwrap_or("send failed")
            ))
            .red(),
        );
    } else {
        lines.push(Line::from(format!(" sent {}", live.sent)).dark_gray());
    }
    frame.render_widget(Paragraph::new(lines), status);
}

/// " ▂▄▆_ -46 dBm" with the bars a board's signal earns.
fn signal_line(h: &Health) -> Option<Line<'static>> {
    let (n, _) = h.signal()?;
    let colour = if n >= 3 {
        Color::Green
    } else if n == 2 {
        HIT
    } else {
        Color::Red
    };
    Some(Line::from(vec![
        Span::raw(" "),
        health::bars(n).fg(colour),
        "▁".repeat(4 - n as usize).dark_gray(),
        format!(" {} dBm", h.rssi.unwrap_or_default()).dark_gray(),
    ]))
}

fn delivered_line(d: f64) -> Line<'static> {
    let pct = d * 100.0;
    let text = format!(" delivered {pct:.1}%");
    if pct >= 95.0 {
        Line::from(text).dark_gray()
    } else if pct >= 70.0 {
        Line::from(text).fg(HIT)
    } else {
        Line::from(text).red()
    }
}

fn render_dashboard(frame: &mut Frame, area: Rect, live: &Live, s: &Settings) {
    let [bass, spectrum] =
        Layout::vertical([Constraint::Length(6), Constraint::Fill(1)]).areas(area);
    render_bass(frame, bass, live, s);
    render_spectrum(frame, spectrum, live, s);
}

fn render_bass(frame: &mut Frame, area: Rect, live: &Live, s: &Settings) {
    let block = Block::bordered().title(" Bass ".bold());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [level, hit, recent] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .areas(inner);

    let gauge = Gauge::default()
        .gauge_style(Style::new().fg(ACCENT).bg(Color::Reset))
        .ratio(f64::from(live.level) / 255.0)
        .label(format!("level {:3}%", u32::from(live.level) * 100 / 255))
        .use_unicode(true);
    frame.render_widget(gauge, level);

    let flash = if live.flashing(s.fade_ms) {
        " ██ HIT ".bold().fg(HIT)
    } else {
        " ·      ".dark_gray()
    };
    let tempo = match live.bpm() {
        Some(b) => Span::raw(format!("~{b} bpm")),
        None => "–".dark_gray(),
    };
    let line = Line::from(vec![
        flash,
        format!("   total {}   tempo ", live.total_hits).into(),
        tempo,
    ]);
    frame.render_widget(Paragraph::new(line), hit);

    // Newest on the right; hits in yellow.
    let width = recent.width as usize;
    let skip = live.history.len().saturating_sub(width);
    let mut bars: Vec<SparklineBar> =
        vec![SparklineBar::from(0u64); width.saturating_sub(live.history.len())];
    bars.extend(live.history.iter().skip(skip).map(|&(lvl, hit)| {
        SparklineBar::from(u64::from(lvl)).style(Some(Style::new().fg(if hit {
            HIT
        } else {
            ACCENT
        })))
    }));
    frame.render_widget(Sparkline::default().data(bars).max(255), recent);
}

fn render_spectrum(frame: &mut Frame, area: Rect, live: &Live, s: &Settings) {
    let title = Line::from(vec![
        " Spectrum ".bold(),
        format!("bass band {:.0}–{:.0} Hz highlighted ", s.low_hz, s.high_hz).dark_gray(),
    ]);
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let gap = 1u16;
    let bar_width = ((inner.width.saturating_sub(1)) / BARS_HZ.len() as u16)
        .saturating_sub(gap)
        .clamp(1, 6);
    let bars: Vec<Bar> = BARS_HZ
        .iter()
        .zip(live.spectrum)
        .map(|(&hz, v)| {
            let in_band = hz >= s.low_hz && hz <= s.high_hz;
            Bar::with_label(format!("{hz:.0}"), (v * 100.0) as u64)
                .text_value("")
                .style(Style::new().fg(if in_band { ACCENT } else { Color::DarkGray }))
        })
        .collect();
    let chart = BarChart::vertical(bars)
        .bar_width(bar_width)
        .bar_gap(gap)
        .max(100)
        .label_style(Style::new().dark_gray());
    frame.render_widget(chart, inner);
}

fn render_listen(frame: &mut Frame, area: Rect, app: &App, live: &Live) {
    let on = app.listener.is_on();
    let state = if on {
        Line::from(vec![" ● ".green(), "listening".bold().green()])
    } else {
        Line::from(vec![" ○ ".dark_gray(), "stopped".bold()])
    };
    let audio = if !on {
        "–".dark_gray()
    } else if live.audio_seen {
        "receiving".green()
    } else {
        "waiting for macOS…".dark_gray()
    };
    let row = |name: &str, value: Span<'static>| {
        Line::from(vec![format!("   {name:<10}").dark_gray(), value])
    };
    let lines = vec![
        Line::raw(""),
        state,
        Line::raw(""),
        row(
            "source",
            "everything the Mac plays (bass-led itself excluded)".into(),
        ),
        row("format", format!("{} kHz mono", SAMPLE_RATE / 1000).into()),
        row("audio", audio),
        row(
            "packets",
            format!("{} sent · {} failed", live.sent, live.failed).into(),
        ),
        Line::raw(""),
        Line::from(vec![
            "   enter".bold(),
            " or ".dark_gray(),
            "space".bold(),
            if on {
                " to stop; the LED turns off".dark_gray()
            } else {
                " to start".dark_gray()
            },
        ]),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(panel(" Listening ", false)),
        area,
    );
}

fn render_board(frame: &mut Frame, area: Rect, app: &mut App, s: &Settings) {
    let [health_area, settings] =
        Layout::vertical([Constraint::Length(8), Constraint::Fill(1)]).areas(area);
    render_health(frame, health_area, app, s);
    render_settings(frame, settings, app, s, " Board ");
    if app.picker.is_some() {
        render_picker(frame, area, app);
    }
}

fn render_health(frame: &mut Frame, area: Rect, app: &App, s: &Settings) {
    let board = app.board.lock().unwrap().clone();
    let row = |name: &str, value: Line<'static>| {
        let mut spans = vec![format!("   {name:<10}").dark_gray()];
        spans.extend(value.spans);
        Line::from(spans)
    };
    let mut lines = vec![Line::raw("")];
    match (board.state, &board.health) {
        (State::Broadcast, _) => {
            lines.push(
                Line::from("   Sending to every board on the network (broadcast).").fg(ACCENT),
            );
            lines.push(Line::from(
                "   Pick one with Find boards to see its health here.".dark_gray(),
            ));
        }
        (State::Checking, _) => {
            lines.push(Line::from(format!("   asking {} …", s.host)).dark_gray());
        }
        (State::Offline, _) => {
            let since = board
                .last_reply
                .map(|t| format!(" for {}", health::duration(t.elapsed().as_secs())))
                .unwrap_or_default();
            lines.push(Line::from(format!("   ● no reply from {}{since}", s.host)).red());
            lines.push(Line::from(
                "   Check it has power and is on 2.4 GHz Wi-Fi, or use Find boards.".dark_gray(),
            ));
        }
        (State::Online, Some(h)) if !h.is_bass_led() => {
            lines.push(
                Line::from(format!(
                    "   {} answers, but it is not bass-led firmware",
                    s.host
                ))
                .fg(HIT),
            );
        }
        (State::Online, Some(h)) => {
            lines.push(row(
                "firmware",
                Line::from(vec![
                    "● ".green(),
                    format!("bass-led {}", h.fw).bold(),
                    format!("  ·  MicroPython {}", h.mpy).dark_gray(),
                ]),
            ));
            let mut sig = signal_line(h).unwrap_or_else(|| Line::from(" –"));
            if let Some((_, word)) = h.signal() {
                sig.spans.push(format!("  {word}").dark_gray());
            }
            lines.push(row("signal", sig));
            lines.push(row(
                "uptime",
                Line::from(vec![
                    health::duration(h.uptime_s).into(),
                    format!(
                        "  ·  restarts seen {}{}",
                        board.restarts,
                        h.reset
                            .as_ref()
                            .map(|r| format!("  ·  last restart: {r}"))
                            .unwrap_or_default()
                    )
                    .dark_gray(),
                ]),
            ));
            let delivered = match board.delivered {
                Some(d) => delivered_line(d)
                    .spans
                    .into_iter()
                    .map(|sp| {
                        let c = sp.content.trim_start().to_string();
                        Span::styled(c, sp.style)
                    })
                    .collect::<Vec<_>>(),
                None => vec!["delivered –".dark_gray()],
            };
            let mut pk = delivered;
            pk.push(format!("  ·  board got {} packets, {} hits", h.packets, h.hits).dark_gray());
            lines.push(row("packets", Line::from(pk)));
            lines.push(row(
                "memory",
                Line::from(vec![
                    format!("{} free", health::kilobytes(h.free_mem)).into(),
                    format!("  ·  mac {}", h.mac).dark_gray(),
                ]),
            ));
        }
        (State::Online, None) => {}
    }
    frame.render_widget(Paragraph::new(lines).block(panel(" Health ", false)), area);
}

fn render_picker(frame: &mut Frame, area: Rect, app: &mut App) {
    let height = (app.found.len() as u16 + 4).min(area.height);
    let width = 64.min(area.width);
    let popup = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    let items: Vec<ListItem> = app
        .found
        .iter()
        .map(|f| {
            let h = &f.health;
            let what = if h.is_bass_led() {
                format!("bass-led {}", h.fw)
            } else {
                "not bass-led".into()
            };
            let sig = h.rssi.map(|r| format!("{r} dBm")).unwrap_or_default();
            ListItem::new(Line::from(vec![
                format!("{:<16}", f.addr.ip()).bold(),
                format!("{what:<16}").into(),
                format!("{sig:<9}").dark_gray(),
                format!("up {}", health::duration(h.uptime_s)).dark_gray(),
            ]))
        })
        .collect();
    let title = match app.found.len() {
        1 => " 1 board found ".to_string(),
        n => format!(" {n} boards found "),
    };
    let list = List::new(items)
        .block(panel(&title, true))
        .highlight_symbol(" ▸ ")
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always)
        .highlight_style(Style::new().add_modifier(Modifier::BOLD).fg(HIT));
    frame.render_widget(Clear, popup);
    if let Some(state) = app.picker.as_mut() {
        frame.render_stateful_widget(list, popup, state);
    }
}

fn render_settings(frame: &mut Frame, area: Rect, app: &mut App, s: &Settings, title: &str) {
    let focused = app.focus == Focus::Screen;
    let selected = app.field();
    let items: Vec<ListItem> = app
        .screen()
        .fields()
        .iter()
        .map(|&f| {
            let is_sel = focused && Some(f) == selected;
            let value = match &app.editing {
                Some(text) if is_sel => Span::raw(format!(" {text}▏")).fg(HIT),
                _ if f == Field::Find && app.is_finding() => " searching…".fg(ACCENT),
                _ => Span::raw(format!(" {}", f.value(s))),
            };
            let mut spans = vec![Span::raw(format!("{:<13}", f.name())), value];
            if is_sel {
                spans.push(format!("   {}", f.help()).dark_gray());
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let mut list = List::new(items)
        .block(panel(title, focused))
        .highlight_symbol(" ▸ ")
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always);
    if focused {
        list = list.highlight_style(Style::new().add_modifier(Modifier::BOLD).fg(HIT));
    }
    // Without focus, show no selection so it reads as "press tab to edit".
    let mut state = if focused {
        app.fields
    } else {
        ratatui::widgets::ListState::default()
    };
    frame.render_stateful_widget(list, area, &mut state);
    if focused {
        app.fields = state;
    }
}
