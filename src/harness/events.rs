use anyhow::{anyhow, Result};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnId(u64);

impl TurnId {
    pub fn first() -> Self {
        Self(0)
    }

    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

pub struct HarnessEvent {
    pub turn: TurnId,
    pub kind: EventKind,
}

pub enum EventKind {
    TokenDelta(String),
    ToolOutput(String),
    ApprovalRequired(ApprovalRequest),
    TurnFinished,
    TurnCancelled,
    Error(String),
}

impl EventKind {
    pub fn ends_turn(&self) -> bool {
        matches!(
            self,
            Self::TurnFinished | Self::TurnCancelled | Self::Error(_)
        )
    }
}

pub struct ApprovalRequest {
    pub tool_name: String,
    reply: oneshot::Sender<bool>,
}

impl ApprovalRequest {
    pub fn new(tool_name: String, reply: oneshot::Sender<bool>) -> Self {
        Self { tool_name, reply }
    }

    pub fn respond(self, approved: bool) -> Result<()> {
        self.reply
            .send(approved)
            .map_err(|_| anyhow!("the agent is no longer waiting for approval"))
    }
}
