use anyhow::{Context, Result};
use tokio::sync::{mpsc, oneshot};

use super::events::{ApprovalRequest, EventKind, HarnessEvent, TurnId};

pub struct Turn {
    id: TurnId,
    events: mpsc::Sender<HarnessEvent>,
}

impl Turn {
    pub fn new(id: TurnId, events: mpsc::Sender<HarnessEvent>) -> Self {
        Self { id, events }
    }

    pub async fn emit(&self, kind: EventKind) -> Result<()> {
        self.events
            .send(HarnessEvent {
                turn: self.id,
                kind,
            })
            .await
            .context("the user interface is no longer listening")
    }

    pub async fn request_approval(&self, tool_name: &str) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        let request = ApprovalRequest::new(tool_name.to_string(), reply);
        self.emit(EventKind::ApprovalRequired(request)).await?;
        response
            .await
            .context("the user interface closed before answering")
    }
}
