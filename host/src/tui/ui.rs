//! Layout: sidebar menu on the left, the selected screen on the right,
//! a message line and context-sensitive key help at the bottom.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Bar, BarChart, Block, Gauge, List, ListItem, Paragraph, Sparkline, SparklineBar,
};

use super::app::{App, Focus, Screen};
use crate::audio::capture::SAMPLE_RATE;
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
        Screen::Board => render_settings(frame, main, app, &s, " Board "),
    }

    if let Some(note) = &app.notice {
        frame.render_widget(Paragraph::new(format!(" {note}")).fg(HIT), message);
    } else if let Some(msg) = &live.message {
        frame.render_widget(Paragraph::new(format!(" {msg}")).red(), message);
    }
    frame.render_widget(Paragraph::new(key_help(app)), footer);
}

fn key_help(app: &App) -> Line<'static> {
    let keys: &[(&str, &str)] = if app.editing.is_some() {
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

    let sending = if live.failed > 0 {
        Line::from(format!(
            " ● {}",
            live.last_error.as_deref().unwrap_or("send failed")
        ))
        .red()
    } else if live.sent > 0 {
        Line::from(format!(" ● sent {}", live.sent)).green()
    } else {
        Line::from(" ○ nothing sent yet").dark_gray()
    };
    let lines = vec![
        Line::raw(""),
        Line::from(" board".dark_gray()),
        Line::raw(format!(" {}", s.host)),
        Line::from(format!(" port {}", s.port).dark_gray()),
        sending,
    ];
    frame.render_widget(Paragraph::new(lines), status);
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
