use anyhow::{bail, Context, Result};
use tokio_util::sync::CancellationToken;

use super::events::EventKind;
use super::executor::PlanExecutor;
use super::llm::LlmClient;
use super::message::{AssistantMessage, Message, ToolCall, ToolDefinition};
use super::plan::{execute_tool_definition, ExecutionPlan, EXECUTE_TOOL_NAME};
use super::reference::REFERENCE_GUIDE;
use super::tools::Toolbox;
use super::turn::Turn;

const SYSTEM_PROMPT: &str = "You are a helpfull coding assistant.\
Use the available tools when they help you complete the task. \
When the task is complete, reply with a concise final answer.\n\n\
Call tools only through the execute tool. These are the tools it can run:\n";

pub struct Agent {
    client: LlmClient,
    toolbox: Toolbox,
    max_steps: usize,
    history: Vec<Message>,
}

enum TurnOutcome {
    Finished,
    Failed(anyhow::Error),
    Cancelled,
}

impl Agent {
    pub fn new(client: LlmClient, toolbox: Toolbox, max_steps: usize) -> Self {
        let system_prompt = format!("{SYSTEM_PROMPT}{}\n{REFERENCE_GUIDE}", toolbox.catalog());
        Self {
            client,
            toolbox,
            max_steps,
            history: vec![Message::System {
                content: system_prompt,
            }],
        }
    }

    pub async fn run(
        &mut self,
        input: String,
        turn: &Turn,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let history_before_turn = self.history.len();
        let outcome = tokio::select! {
            biased;
            () = cancellation.cancelled() => TurnOutcome::Cancelled,
            result = self.converse(input, turn) => match result {
                Ok(()) => TurnOutcome::Finished,
                Err(error) => TurnOutcome::Failed(error),
            },
        };

        match outcome {
            TurnOutcome::Finished => turn.emit(EventKind::TurnFinished).await,
            TurnOutcome::Failed(error) => {
                self.history.truncate(history_before_turn);
                turn.emit(EventKind::Error(format!("{error:#}"))).await
            }
            TurnOutcome::Cancelled => {
                self.history.truncate(history_before_turn);
                turn.emit(EventKind::TurnCancelled).await
            }
        }
    }

    async fn converse(&mut self, input: String, turn: &Turn) -> Result<()> {
        self.history.push(Message::User { content: input });
        let tool_definitions = vec![execute_tool_definition(&self.toolbox.names())];

        for _ in 0..self.max_steps {
            let reply = self.stream_reply(&tool_definitions, turn).await?;
            let tool_calls = reply.tool_calls.clone().unwrap_or_default();
            self.history.push(Message::Assistant(reply));

            if tool_calls.is_empty() {
                return Ok(());
            }
            for call in tool_calls {
                let output = self.handle_tool_call(&call, turn).await?;
                self.history.push(Message::Tool {
                    tool_name: call.function.name,
                    content: output,
                });
            }
        }

        bail!(
            "the agent stopped after {} steps without a final answer",
            self.max_steps
        )
    }

    async fn stream_reply(
        &self,
        tool_definitions: &[ToolDefinition],
        turn: &Turn,
    ) -> Result<AssistantMessage> {
        let mut stream = self.client.chat(&self.history, tool_definitions).await?;
        let mut reply = AssistantMessage::default();
        while let Some(chunk) = stream.next_chunk().await? {
            if !chunk.content.is_empty() {
                turn.emit(EventKind::TokenDelta(chunk.content.clone()))
                    .await?;
            }
            reply.append(chunk);
        }
        Ok(reply)
    }

    async fn handle_tool_call(&self, call: &ToolCall, turn: &Turn) -> Result<String> {
        let name = &call.function.name;
        if name != EXECUTE_TOOL_NAME {
            return Ok(format!(
                "Unknown tool: {name}. Use the {EXECUTE_TOOL_NAME} tool."
            ));
        }
        let plan = match ExecutionPlan::parse(&call.function.arguments, &self.toolbox.names()) {
            Ok(plan) => plan,
            Err(error) => return Ok(format!("Error: {error:#}")),
        };
        let reports = PlanExecutor::new(&self.toolbox, turn).run(plan).await?;
        serde_json::to_string(&reports).context("failed to serialize the execution results")
    }
}
