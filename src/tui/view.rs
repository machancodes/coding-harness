use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::Frame;

use super::app::{App, Entry, Status};

const INPUT_HEIGHT: u16 = 3;
const BORDER_WIDTH: u16 = 1;
const USER_STYLE: Style = Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD);
const AGENT_STYLE: Style = Style::new().fg(Color::Green).add_modifier(Modifier::BOLD);
const TOOL_OUTPUT_STYLE: Style = Style::new().fg(Color::Gray);
const NOTICE_STYLE: Style = Style::new().fg(Color::DarkGray);
const TOOL_OUTPUT_PREFIX: &str = "  │ ";
const ERROR_STYLE: Style = Style::new().fg(Color::Red).add_modifier(Modifier::BOLD);

pub fn draw(frame: &mut Frame, app: &App) {
    let [transcript_area, input_area] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(INPUT_HEIGHT)])
            .areas(frame.area());
    draw_transcript(frame, app, transcript_area);
    draw_input(frame, app, input_area);
}

fn draw_transcript(frame: &mut Frame, app: &App, area: Rect) {
    let lines: Vec<Line> = app.transcript().iter().flat_map(entry_lines).collect();
    let block = Block::bordered().title(" Conversation ");
    let visible_area = block.inner(area);
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });

    let total_lines = u16::try_from(paragraph.line_count(visible_area.width)).unwrap_or(u16::MAX);
    let bottom_offset = total_lines.saturating_sub(visible_area.height);
    let scroll_offset = bottom_offset.saturating_sub(app.scroll_from_bottom());

    frame.render_widget(paragraph.block(block).scroll((scroll_offset, 0)), area);
}

fn draw_input(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::bordered().title(input_title(app.status()));
    frame.render_widget(Paragraph::new(app.input()).block(block), area);

    if matches!(app.status(), Status::Idle) {
        frame.set_cursor_position(cursor_position(app.input(), area));
    }
}

fn input_title(status: &Status) -> String {
    match status {
        Status::Idle => " Message · Enter to send · ↑/↓ to scroll · Esc to quit ".to_string(),
        Status::Thinking => " Thinking… · Esc to cancel ".to_string(),
        Status::AwaitingApproval(request) => {
            format!(" Allow {}? (y/n) · Esc to cancel ", request.tool_name)
        }
        Status::Cancelling => " Cancelling… ".to_string(),
    }
}

fn cursor_position(input: &str, area: Rect) -> Position {
    let typed_width = u16::try_from(input.chars().count()).unwrap_or(u16::MAX);
    let usable_width = area.width.saturating_sub(2 * BORDER_WIDTH);
    Position::new(
        area.x + BORDER_WIDTH + typed_width.min(usable_width),
        area.y + BORDER_WIDTH,
    )
}

fn entry_lines(entry: &Entry) -> Vec<Line<'static>> {
    let mut lines = match entry {
        Entry::User(text) => labelled_lines("You", USER_STYLE, text),
        Entry::Agent(text) => labelled_lines("Agent", AGENT_STYLE, text),
        Entry::ToolOutput(output) => output
            .iter()
            .map(|line| Line::styled(format!("{TOOL_OUTPUT_PREFIX}{line}"), TOOL_OUTPUT_STYLE))
            .collect(),
        Entry::Notice(text) => vec![Line::styled(text.clone(), NOTICE_STYLE)],
        Entry::Error(text) => labelled_lines("Error", ERROR_STYLE, text),
    };
    lines.push(Line::default());
    lines
}

fn labelled_lines(label: &str, style: Style, text: &str) -> Vec<Line<'static>> {
    let mut lines = vec![Line::styled(format!("{label}:"), style)];
    lines.extend(text.lines().map(|line| Line::raw(line.to_string())));
    lines
}
