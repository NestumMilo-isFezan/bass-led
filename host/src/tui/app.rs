//! Dashboard state, key handling and the draw loop.

use std::time::Duration;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::widgets::ListState;

use super::settings::Field;
use super::ui;
use crate::config::Settings;
use crate::engine::{Live, Shared};

pub struct App {
    pub settings: Shared<Settings>,
    pub live: Shared<Live>,
    /// Values at startup, for the reset key.
    pub start: Settings,
    pub list: ListState,
    quit: bool,
}

impl App {
    pub fn new(settings: Shared<Settings>, live: Shared<Live>) -> App {
        let start = settings.lock().unwrap().clone();
        App {
            settings,
            live,
            start,
            list: ListState::default().with_selected(Some(0)),
            quit: false,
        }
    }

    pub fn selected(&self) -> Field {
        Field::ALL[self.list.selected().unwrap_or(0).min(Field::ALL.len() - 1)]
    }

    /// Draws ~20 times a second until the user quits.
    pub fn run(mut self) -> anyhow::Result<()> {
        let mut terminal = ratatui::init();
        let result = (|| {
            while !self.quit {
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
        result
    }

    fn on_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        let n = Field::ALL.len();
        let i = self.list.selected().unwrap_or(0);
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Up | KeyCode::Char('k') => self.list.select(Some((i + n - 1) % n)),
            KeyCode::Down | KeyCode::Char('j') => self.list.select(Some((i + 1) % n)),
            KeyCode::Right | KeyCode::Char('l' | '=' | '+') => self.adjust(1),
            KeyCode::Left | KeyCode::Char('h' | '-') => self.adjust(-1),
            KeyCode::Char('m') => Field::Mode.adjust(&mut self.settings.lock().unwrap(), 1),
            KeyCode::Char('r') => *self.settings.lock().unwrap() = self.start.clone(),
            _ => {}
        }
    }

    fn adjust(&mut self, dir: i32) {
        let field = self.selected();
        field.adjust(&mut self.settings.lock().unwrap(), dir);
    }
}
