mod app;
mod view;

use anyhow::{Context, Result};
use futures::StreamExt;
use ratatui::crossterm::event::{Event, EventStream};
use ratatui::DefaultTerminal;
use tokio::sync::mpsc;

use crate::harness::{HarnessEvent, Session};
use app::App;

const MAX_EVENTS_PER_FRAME: usize = 64;

pub async fn run(session: Session, harness_events: mpsc::Receiver<HarnessEvent>) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run_event_loop(&mut terminal, App::new(session), harness_events).await;
    ratatui::restore();
    result
}

async fn run_event_loop(
    terminal: &mut DefaultTerminal,
    mut app: App,
    mut harness_events: mpsc::Receiver<HarnessEvent>,
) -> Result<()> {
    let mut terminal_events = EventStream::new();
    while !app.should_quit() {
        terminal.draw(|frame| view::draw(frame, &app))?;
        tokio::select! {
            terminal_event = terminal_events.next() => {
                let terminal_event = terminal_event
                    .context("the terminal input closed")?
                    .context("failed to read terminal input")?;
                if let Event::Key(key) = terminal_event {
                    app.handle_key(key).await?;
                }
            }
            harness_event = harness_events.recv() => {
                let harness_event = harness_event.context("the agent stopped unexpectedly")?;
                app.apply(harness_event);
                apply_pending_events(&mut app, &mut harness_events);
            }
        }
    }
    Ok(())
}

fn apply_pending_events(app: &mut App, harness_events: &mut mpsc::Receiver<HarnessEvent>) {
    for _ in 0..MAX_EVENTS_PER_FRAME {
        let Ok(harness_event) = harness_events.try_recv() else {
            return;
        };
        app.apply(harness_event);
    }
}
