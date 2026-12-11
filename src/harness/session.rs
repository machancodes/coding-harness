use anyhow::{Context, Result};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::agent::Agent;
use super::events::{HarnessEvent, TurnId};
use super::turn::Turn;

const PENDING_REQUEST_CAPACITY: usize = 8;
const PENDING_EVENT_CAPACITY: usize = 256;

pub struct Session {
    requests: mpsc::Sender<TurnRequest>,
    next_turn: TurnId,
}

pub struct TurnHandle {
    pub id: TurnId,
    cancellation: CancellationToken,
}

impl TurnHandle {
    pub fn cancel(&self) {
        self.cancellation.cancel();
    }
}

struct TurnRequest {
    id: TurnId,
    input: String,
    cancellation: CancellationToken,
}

impl Session {
    pub fn start(agent: Agent) -> (Self, mpsc::Receiver<HarnessEvent>) {
        let (request_sender, request_receiver) = mpsc::channel(PENDING_REQUEST_CAPACITY);
        let (event_sender, event_receiver) = mpsc::channel(PENDING_EVENT_CAPACITY);
        tokio::spawn(serve(agent, request_receiver, event_sender));
        let session = Self {
            requests: request_sender,
            next_turn: TurnId::first(),
        };
        (session, event_receiver)
    }

    pub async fn submit(&mut self, input: String) -> Result<TurnHandle> {
        let id = self.next_turn;
        self.next_turn = id.next();
        let cancellation = CancellationToken::new();
        let request = TurnRequest {
            id,
            input,
            cancellation: cancellation.clone(),
        };
        self.requests
            .send(request)
            .await
            .context("the agent is no longer running")?;
        Ok(TurnHandle { id, cancellation })
    }
}

async fn serve(
    mut agent: Agent,
    mut requests: mpsc::Receiver<TurnRequest>,
    events: mpsc::Sender<HarnessEvent>,
) {
    while let Some(request) = requests.recv().await {
        let turn = Turn::new(request.id, events.clone());
        let outcome = agent.run(request.input, &turn, &request.cancellation).await;
        if outcome.is_err() {
            break;
        }
    }
}
