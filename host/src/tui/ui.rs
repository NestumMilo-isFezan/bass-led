//! Dashboard layout: header, Bass, Spectrum, Settings, footer.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Bar, BarChart, Block, Gauge, List, ListItem, Paragraph, Sparkline, SparklineBar,
};

use super::app::App;
use super::settings::Field;
use crate::config::Settings;
use crate::dsp::spectrum::BARS_HZ;
use crate::engine::Live;

const ACCENT: Color = Color::Cyan;
const HIT: Color = Color::Yellow;

pub fn render(frame: &mut Frame, app: &mut App) {
    let live = app.live.lock().unwrap().clone();
    let s = app.settings.lock().unwrap().clone();

    let [header, bass, spectrum, settings, message, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(7),
        Constraint::Length(Field::ALL.len() as u16 + 2),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    render_header(frame, header, &live, &s);
    render_bass(frame, bass, &live, &s);
    render_spectrum(frame, spectrum, &live, &s);
    render_settings(frame, settings, app, &s);

    if let Some(msg) = &live.message {
        frame.render_widget(Paragraph::new(format!(" {msg}")).red(), message);
    }
    let keys = Line::from(vec![
        " ↑↓".bold(),
        " select  ".dark_gray(),
        "←→".bold(),
        " adjust  ".dark_gray(),
        "m".bold(),
        " mode  ".dark_gray(),
        "r".bold(),
        " reset  ".dark_gray(),
        "q".bold(),
        " quit".dark_gray(),
    ]);
    frame.render_widget(Paragraph::new(keys), footer);
}

fn render_header(frame: &mut Frame, area: Rect, live: &Live, s: &Settings) {
    let left = Line::from(vec![
        " bass-led".bold().fg(ACCENT),
        format!("  → {}:{}", s.host, s.port).dark_gray(),
    ]);
    let right = if let Some(err) = live.last_error.as_ref().filter(|_| live.failed > 0) {
        Line::from(format!("● {err} ")).red()
    } else if live.sent > 0 {
        Line::from(format!("● sending  {} packets ", live.sent)).green()
    } else if live.audio_seen {
        Line::from("○ waiting ").dark_gray()
    } else {
        Line::from("○ waiting for audio ").dark_gray()
    };
    frame.render_widget(Paragraph::new(left), area);
    frame.render_widget(Paragraph::new(right).right_aligned(), area);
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

fn render_settings(frame: &mut Frame, area: Rect, app: &mut App, s: &Settings) {
    let selected = app.selected();
    let items: Vec<ListItem> = Field::ALL
        .iter()
        .map(|&f| {
            let mut spans = vec![
                Span::raw(format!("{:<13}", f.name())),
                Span::raw(format!(" {:<10}", f.value(s))),
            ];
            if f == selected {
                spans.push(format!("  {}", f.help()).dark_gray());
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let list = List::new(items)
        .block(Block::bordered().title(" Settings ".bold()))
        .highlight_symbol(" ▸ ")
        .highlight_style(Style::new().add_modifier(Modifier::BOLD).fg(HIT));
    frame.render_stateful_widget(list, area, &mut app.list);
}
