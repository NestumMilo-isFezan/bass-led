//! TUI state, key handling and the draw loop.
//!
//! A sidebar menu picks one of four screens. Keys go to the menu until Tab
//! (or Enter) moves focus into a settings screen; Esc moves it back.

use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::widgets::ListState;

use super::settings::Field;
use super::ui;
use crate::board::client::{self, Found};
use crate::board::monitor::BoardStatus;
use crate::config::Settings;
use crate::engine::{Live, Shared};
use crate::listen::Listener;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Listen,
    Capture,
    Board,
}

impl Screen {
    pub const ALL: [Screen; 4] = [
        Screen::Dashboard,
        Screen::Listen,
        Screen::Capture,
        Screen::Board,
    ];

    /// Settings shown on this screen (empty if it has none).
    pub fn fields(self) -> &'static [Field] {
        match self {
            Screen::Capture => &Field::CAPTURE,
            Screen::Board => &Field::BOARD,
            Screen::Dashboard | Screen::Listen => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Menu,
    Screen,
}

pub struct App {
    pub settings: Shared<Settings>,
    pub live: Shared<Live>,
    pub listener: Listener,
    /// Values at startup, for the reset key.
    pub start: Settings,
    pub menu: ListState,
    pub focus: Focus,
    /// Selected setting on the Capture and Board screens.
    pub fields: ListState,
    /// Text being typed into a Board IP or UDP port field.
    pub editing: Option<String>,
    /// One-line note for the user (cleared by the next key).
    pub notice: Option<String>,
    pub board: Shared<BoardStatus>,
    /// A board search running in the background.
    finding: Option<Receiver<anyhow::Result<Vec<Found>>>>,
    /// The search was started because `--host` was left out.
    auto_finding: bool,
    /// Boards from the last search, and the selection when picking one.
    pub found: Vec<Found>,
    pub picker: Option<ListState>,
    quit: bool,
}

impl App {
    pub fn new(
        settings: Shared<Settings>,
        live: Shared<Live>,
        listener: Listener,
        board: Shared<BoardStatus>,
    ) -> App {
        let start = settings.lock().unwrap().clone();
        App {
            settings,
            live,
            listener,
            start,
            menu: ListState::default().with_selected(Some(0)),
            focus: Focus::Menu,
            fields: ListState::default().with_selected(Some(0)),
            editing: None,
            notice: None,
            board,
            finding: None,
            auto_finding: false,
            found: Vec::new(),
            picker: None,
            quit: false,
        }
    }

    /// Searches for the board in the background; with one result it is used
    /// right away (for `--host auto`).
    pub fn auto_find(mut self) -> App {
        self.find_boards();
        self.auto_finding = true;
        self
    }

    pub fn is_finding(&self) -> bool {
        self.finding.is_some()
    }

    fn find_boards(&mut self) {
        if self.finding.is_some() {
            return;
        }
        let port = self.settings.lock().unwrap().port;
        self.listener.control().hold.store(true, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(client::discover(port));
        });
        self.finding = Some(rx);
        self.auto_finding = false;
        self.notice = Some("searching the network for boards… (LED paused for 1.5 s)".into());
    }

    /// Picks up a finished search.
    fn tick(&mut self) {
        let Some(rx) = &self.finding else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("search stopped")),
        };
        self.finding = None;
        self.listener.control().hold.store(false, Ordering::Relaxed);
        self.on_found(result);
    }

    fn on_found(&mut self, result: anyhow::Result<Vec<Found>>) {
        let auto = std::mem::take(&mut self.auto_finding);
        match result {
            Err(e) => self.notice = Some(format!("search failed: {e:#}")),
            Ok(found) if found.is_empty() => {
                self.notice = Some(if auto {
                    "no board answered · sending to every board (Board → Find boards to retry)"
                        .into()
                } else {
                    "no board answered · is it powered and on 2.4 GHz Wi-Fi?".into()
                });
            }
            Ok(found) if auto && found.len() == 1 => {
                let ip = found[0].addr.ip().to_string();
                self.settings.lock().unwrap().host = ip.clone();
                self.start.host = ip.clone();
                self.notice = Some(format!("found the board at {ip}"));
                self.found = found;
            }
            Ok(found) => {
                self.notice = Some(match found.len() {
                    1 => "found 1 board · enter to use it, esc to keep the current one".into(),
                    n => format!("found {n} boards · ↑↓ pick one, enter to use it"),
                });
                self.found = found;
                self.picker = Some(ListState::default().with_selected(Some(0)));
                self.select_screen(
                    Screen::ALL
                        .iter()
                        .position(|s| *s == Screen::Board)
                        .unwrap(),
                );
                self.focus = Focus::Screen;
            }
        }
    }

    fn on_picker_key(&mut self, code: KeyCode) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let n = self.found.len().max(1);
        let i = picker.selected().unwrap_or(0);
        match code {
            KeyCode::Up | KeyCode::Char('k') => picker.select(Some((i + n - 1) % n)),
            KeyCode::Down | KeyCode::Char('j') => picker.select(Some((i + 1) % n)),
            KeyCode::Esc => {
                self.picker = None;
                self.notice = Some("kept the current board".into());
            }
            KeyCode::Enter => {
                if let Some(f) = self.found.get(i) {
                    let ip = f.addr.ip().to_string();
                    let mut s = self.settings.lock().unwrap();
                    self.notice = Some(if s.host == ip {
                        format!("already sending to {ip} · nothing changed")
                    } else {
                        format!("switched from {} to {ip}", s.host)
                    });
                    s.host = ip;
                }
                self.picker = None;
            }
            _ => {}
        }
    }

    pub fn screen(&self) -> Screen {
        Screen::ALL[self.menu.selected().unwrap_or(0).min(Screen::ALL.len() - 1)]
    }

    pub fn field(&self) -> Option<Field> {
        let fields = self.screen().fields();
        fields
            .get(
                self.fields
                    .selected()
                    .unwrap_or(0)
                    .min(fields.len().saturating_sub(1)),
            )
            .copied()
    }

    /// Draws ~20 times a second until the user quits. The terminal goes back
    /// to exactly how it was (alternate screen), leaving nothing behind.
    pub fn run(mut self) -> anyhow::Result<()> {
        let mut terminal = ratatui::init();
        let result = (|| {
            while !self.quit {
                self.tick();
                terminal.draw(|frame| ui::render(frame, &mut self))?;
                if event::poll(Duration::from_millis(50))?
                    && let Event::Key(key) = event::read()?
                    && key.kind == KeyEventKind::Press
                {
                    self.on_key(key.code, key.modifiers);
                }
            }
            Ok(())
        })();
        ratatui::restore();
        self.listener.stop();
        result
    }

    fn on_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        if code == KeyCode::Char('c') && mods.contains(KeyModifiers::CONTROL) {
            self.quit = true;
            return;
        }
        if self.editing.is_some() {
            self.on_edit_key(code);
            return;
        }
        if self.picker.is_some() {
            self.on_picker_key(code);
            return;
        }
        self.notice = None;
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char(' ') => self.toggle_listening(),
            KeyCode::Char(c @ '1'..='4') => {
                self.select_screen(c as usize - '1' as usize);
                self.focus = Focus::Menu;
            }
            _ => match self.focus {
                Focus::Menu => self.on_menu_key(code),
                Focus::Screen => self.on_screen_key(code),
            },
        }
    }

    fn on_menu_key(&mut self, code: KeyCode) {
        let n = Screen::ALL.len();
        let i = self.menu.selected().unwrap_or(0);
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.select_screen((i + n - 1) % n),
            KeyCode::Down | KeyCode::Char('j') => self.select_screen((i + 1) % n),
            KeyCode::Enter | KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => {
                match self.screen() {
                    Screen::Listen if code == KeyCode::Enter => self.toggle_listening(),
                    s if !s.fields().is_empty() => self.focus = Focus::Screen,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn on_screen_key(&mut self, code: KeyCode) {
        let n = self.screen().fields().len().max(1);
        let i = self.fields.selected().unwrap_or(0);
        match code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => self.focus = Focus::Menu,
            KeyCode::Up | KeyCode::Char('k') => self.fields.select(Some((i + n - 1) % n)),
            KeyCode::Down | KeyCode::Char('j') => self.fields.select(Some((i + 1) % n)),
            KeyCode::Right | KeyCode::Char('l' | '=' | '+') => self.adjust(1),
            KeyCode::Left | KeyCode::Char('h' | '-') => self.adjust(-1),
            KeyCode::Enter => match self.field() {
                Some(f) if f.is_text() => {
                    self.editing = Some(f.value(&self.settings.lock().unwrap()));
                }
                Some(Field::Find) => self.find_boards(),
                _ => self.adjust(1),
            },
            KeyCode::Char('r') => {
                let mut s = self.settings.lock().unwrap();
                for f in self.screen().fields() {
                    f.reset(&mut s, &self.start);
                }
                self.notice = Some("reset to the values bass-led started with".into());
            }
            _ => {}
        }
    }

    fn on_edit_key(&mut self, code: KeyCode) {
        let Some(text) = self.editing.as_mut() else {
            return;
        };
        match code {
            KeyCode::Esc => self.editing = None,
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) if (c.is_ascii_digit() || c == '.') && text.len() < 15 => text.push(c),
            KeyCode::Enter => {
                let text = self.editing.take().unwrap_or_default();
                if let Some(field) = self.field() {
                    let mut s = self.settings.lock().unwrap();
                    match field.set_text(&mut s, &text) {
                        Ok(()) => {
                            self.notice = Some(format!("sending to {}:{} now", s.host, s.port))
                        }
                        Err(e) => self.notice = Some(e),
                    }
                }
            }
            _ => {}
        }
    }

    fn select_screen(&mut self, i: usize) {
        if self.menu.selected() != Some(i) {
            self.menu.select(Some(i));
            self.fields.select(Some(0));
        }
    }

    fn toggle_listening(&mut self) {
        if let Err(e) = self.listener.toggle() {
            self.notice = Some(format!("{e:#}"));
        }
    }

    fn adjust(&mut self, dir: i32) {
        if let Some(field) = self.field() {
            field.adjust(&mut self.settings.lock().unwrap(), dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Control;
    use std::sync::{Arc, Mutex, mpsc::sync_channel};

    fn app() -> App {
        let (tx, _rx) = sync_channel(1);
        let listener = Listener::new(tx, Control::new());
        let settings = Settings {
            host: crate::config::BROADCAST.into(),
            ..Settings::default()
        };
        App::new(
            Arc::new(Mutex::new(settings)),
            Arc::new(Mutex::new(Live::default())),
            listener,
            Arc::new(Mutex::new(BoardStatus::default())),
        )
    }

    fn press(app: &mut App, keys: &[KeyCode]) {
        for &k in keys {
            app.on_key(k, KeyModifiers::NONE);
        }
    }

    #[test]
    fn number_keys_jump_to_screens() {
        let mut a = app();
        press(&mut a, &[KeyCode::Char('4')]);
        assert_eq!(a.screen(), Screen::Board);
        press(&mut a, &[KeyCode::Char('3')]);
        assert_eq!(a.screen(), Screen::Capture);
        press(&mut a, &[KeyCode::Down, KeyCode::Down]);
        assert_eq!(a.screen(), Screen::Dashboard, "menu wraps around");
    }

    #[test]
    fn tab_moves_into_settings_and_esc_back() {
        let mut a = app();
        press(&mut a, &[KeyCode::Char('3'), KeyCode::Tab]);
        assert_eq!(a.focus, Focus::Screen);
        press(&mut a, &[KeyCode::Right]);
        assert!((a.settings.lock().unwrap().sensitivity - 1.45).abs() < 1e-9);
        press(&mut a, &[KeyCode::Char('r')]);
        assert!((a.settings.lock().unwrap().sensitivity - 1.4).abs() < 1e-9);
        press(&mut a, &[KeyCode::Esc]);
        assert_eq!(a.focus, Focus::Menu);
    }

    #[test]
    fn dashboard_has_nothing_to_focus() {
        let mut a = app();
        press(&mut a, &[KeyCode::Tab]);
        assert_eq!(a.focus, Focus::Menu);
    }

    #[test]
    fn typing_a_board_ip() {
        let mut a = app();
        press(&mut a, &[KeyCode::Char('4'), KeyCode::Tab, KeyCode::Enter]);
        assert!(a.editing.is_some());
        // Clear the old value, type a new one; q and space are text-safe while editing.
        press(&mut a, &[KeyCode::Backspace; 15]);
        for c in "10.0.0.7".chars() {
            press(&mut a, &[KeyCode::Char(c)]);
        }
        press(&mut a, &[KeyCode::Char('q'), KeyCode::Enter]);
        assert!(a.editing.is_none());
        assert!(!a.quit);
        assert_eq!(a.settings.lock().unwrap().host, "10.0.0.7");
    }

    #[test]
    fn a_bad_ip_keeps_the_old_one() {
        let mut a = app();
        press(&mut a, &[KeyCode::Char('4'), KeyCode::Tab, KeyCode::Enter]);
        press(&mut a, &[KeyCode::Backspace; 15]);
        for c in "10.0.0".chars() {
            press(&mut a, &[KeyCode::Char(c)]);
        }
        press(&mut a, &[KeyCode::Enter]);
        assert_eq!(a.settings.lock().unwrap().host, "255.255.255.255");
        assert!(a.notice.is_some());
    }

    fn found(ips: &[&str]) -> Vec<Found> {
        ips.iter()
            .map(|ip| Found {
                addr: format!("{ip}:4210").parse().unwrap(),
                health: Default::default(),
            })
            .collect()
    }

    #[test]
    fn auto_find_uses_the_only_board() {
        let mut a = app();
        a.auto_finding = true;
        a.on_found(Ok(found(&["10.0.0.9"])));
        assert_eq!(a.settings.lock().unwrap().host, "10.0.0.9");
        assert_eq!(a.start.host, "10.0.0.9", "r resets to the found board");
        assert!(a.picker.is_none());
    }

    #[test]
    fn auto_find_with_no_board_keeps_broadcast() {
        let mut a = app();
        a.auto_finding = true;
        a.on_found(Ok(vec![]));
        assert_eq!(a.settings.lock().unwrap().host, "255.255.255.255");
        assert!(a.notice.as_deref().unwrap().contains("every board"));
    }

    #[test]
    fn several_boards_open_the_picker() {
        let mut a = app();
        a.auto_finding = true;
        a.on_found(Ok(found(&["10.0.0.9", "10.0.0.12"])));
        assert_eq!(a.screen(), Screen::Board);
        assert!(a.picker.is_some());
        press(&mut a, &[KeyCode::Char('q')]); // ignored while picking
        assert!(!a.quit);
        press(&mut a, &[KeyCode::Down, KeyCode::Enter]);
        assert!(a.picker.is_none());
        assert_eq!(a.settings.lock().unwrap().host, "10.0.0.12");
    }

    #[test]
    fn search_results_and_pick_give_feedback() {
        let mut a = app();
        a.settings.lock().unwrap().host = "10.0.0.9".into();
        a.on_found(Ok(found(&["10.0.0.9"])));
        assert!(a.notice.as_deref().unwrap().starts_with("found 1 board"));
        press(&mut a, &[KeyCode::Enter]);
        assert!(a.notice.as_deref().unwrap().starts_with("already sending"));
    }

    #[test]
    fn esc_closes_the_picker() {
        let mut a = app();
        a.on_found(Ok(found(&["10.0.0.9"])));
        assert!(a.picker.is_some(), "a manual search always lets you pick");
        press(&mut a, &[KeyCode::Esc]);
        assert!(a.picker.is_none());
        assert_eq!(a.settings.lock().unwrap().host, "255.255.255.255");
    }

    #[test]
    fn esc_cancels_typing() {
        let mut a = app();
        press(
            &mut a,
            &[
                KeyCode::Char('4'),
                KeyCode::Tab,
                KeyCode::Down,
                KeyCode::Enter,
            ],
        );
        press(&mut a, &[KeyCode::Char('9'), KeyCode::Esc]);
        assert_eq!(a.settings.lock().unwrap().port, 4210);
        assert_eq!(a.focus, Focus::Screen, "esc only leaves typing");
    }
}
