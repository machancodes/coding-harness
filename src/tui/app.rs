use std::collections::VecDeque;
use std::mem;

use anyhow::Result;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::harness::{ApprovalRequest, EventKind, HarnessEvent, Session, TurnHandle};

const MAX_TRANSCRIPT_ENTRIES: usize = 500;
const MAX_VISIBLE_TOOL_OUTPUT_LINES: usize = 20;

pub enum Entry {
    User(String),
    Agent(String),
    ToolOutput(VecDeque<String>),
    Notice(String),
    Error(String),
}

pub enum Status {
    Idle,
    Thinking,
    AwaitingApproval(ApprovalRequest),
    Cancelling,
}

pub struct App {
    session: Session,
    active_turn: Option<TurnHandle>,
    transcript: VecDeque<Entry>,
    input: String,
    status: Status,
    scroll_from_bottom: u16,
    should_quit: bool,
}

impl App {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            active_turn: None,
            transcript: VecDeque::new(),
            input: String::new(),
            status: Status::Idle,
            scroll_from_bottom: 0,
            should_quit: false,
        }
    }

    pub fn transcript(&self) -> &VecDeque<Entry> {
        &self.transcript
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn scroll_from_bottom(&self) -> u16 {
        self.scroll_from_bottom
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    pub async fn handle_key(&mut self, key: KeyEvent) -> Result<()> {
        if key.kind != KeyEventKind::Press {
            return Ok(());
        }
        if is_control_c(key) {
            self.quit();
            return Ok(());
        }
        match key.code {
            KeyCode::Esc => self.cancel_turn_or_quit(),
            KeyCode::Up => self.scroll_up(),
            KeyCode::Down => self.scroll_down(),
            _ if matches!(self.status, Status::AwaitingApproval(_)) => {
                self.answer_approval(key.code)?
            }
            KeyCode::Enter => self.submit_input().await?,
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char(character) => self.input.push(character),
            _ => {}
        }
        Ok(())
    }

    pub fn apply(&mut self, event: HarnessEvent) {
        let belongs_to_active_turn = self
            .active_turn
            .as_ref()
            .is_some_and(|turn| turn.id == event.turn);
        if !belongs_to_active_turn {
            return;
        }
        if matches!(self.status, Status::Cancelling) && !event.kind.ends_turn() {
            return;
        }

        match event.kind {
            EventKind::TokenDelta(text) => self.append_agent_text(&text),
            EventKind::ToolOutput(line) => self.append_tool_output(line),
            EventKind::ApprovalRequired(request) => {
                self.status = Status::AwaitingApproval(request);
            }
            EventKind::TurnFinished => self.end_turn(),
            EventKind::TurnCancelled => {
                self.record(Entry::Notice("Cancelled".to_string()));
                self.end_turn();
            }
            EventKind::Error(error) => {
                self.record(Entry::Error(error));
                self.end_turn();
            }
        }
    }

    async fn submit_input(&mut self) -> Result<()> {
        if !matches!(self.status, Status::Idle) {
            return Ok(());
        }
        let request = self.input.trim().to_string();
        if request.is_empty() {
            return Ok(());
        }
        self.input.clear();
        self.record(Entry::User(request.clone()));
        self.active_turn = Some(self.session.submit(request).await?);
        self.status = Status::Thinking;
        Ok(())
    }

    fn answer_approval(&mut self, code: KeyCode) -> Result<()> {
        let approved = match code {
            KeyCode::Char('y') => true,
            KeyCode::Char('n') => false,
            _ => return Ok(()),
        };
        let Status::AwaitingApproval(request) = mem::replace(&mut self.status, Status::Thinking)
        else {
            return Ok(());
        };
        self.record(Entry::Notice(describe_decision(
            &request.tool_name,
            approved,
        )));
        request.respond(approved)
    }

    fn cancel_turn_or_quit(&mut self) {
        match &self.active_turn {
            Some(turn) => {
                turn.cancel();
                self.status = Status::Cancelling;
            }
            None => self.quit(),
        }
    }

    fn quit(&mut self) {
        if let Some(turn) = &self.active_turn {
            turn.cancel();
        }
        self.should_quit = true;
    }

    fn end_turn(&mut self) {
        self.active_turn = None;
        self.status = Status::Idle;
    }

    fn append_agent_text(&mut self, text: &str) {
        if let Some(Entry::Agent(answer)) = self.transcript.back_mut() {
            answer.push_str(text);
        } else {
            self.record(Entry::Agent(text.to_string()));
        }
    }

    fn append_tool_output(&mut self, line: String) {
        if let Some(Entry::ToolOutput(lines)) = self.transcript.back_mut() {
            lines.push_back(line);
            if lines.len() > MAX_VISIBLE_TOOL_OUTPUT_LINES {
                lines.pop_front();
            }
        } else {
            self.record(Entry::ToolOutput(VecDeque::from([line])));
        }
    }

    fn record(&mut self, entry: Entry) {
        self.transcript.push_back(entry);
        if self.transcript.len() > MAX_TRANSCRIPT_ENTRIES {
            self.transcript.pop_front();
        }
        self.scroll_from_bottom = 0;
    }

    fn scroll_up(&mut self) {
        self.scroll_from_bottom = self.scroll_from_bottom.saturating_add(1);
    }

    fn scroll_down(&mut self) {
        self.scroll_from_bottom = self.scroll_from_bottom.saturating_sub(1);
    }
}

fn is_control_c(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
}

fn describe_decision(tool_name: &str, approved: bool) -> String {
    let verdict = if approved { "approved" } else { "denied" };
    format!("{tool_name} {verdict}")
}
