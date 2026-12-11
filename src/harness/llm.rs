use std::time::Duration;

use anyhow::{bail, Context, Result};
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};

use super::message::{AssistantMessage, Message, ToolDefinition};

const LINE_SEPARATOR: u8 = b'\n';

pub struct LlmClient {
    http: Client,
    endpoint: String,
    model: String,
    context_window: u32,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [Message],
    tools: &'a [ToolDefinition],
    stream: bool,
    options: ModelOptions,
}

#[derive(Serialize)]
struct ModelOptions {
    num_ctx: u32,
}

#[derive(Deserialize)]
struct ChatChunk {
    message: Option<AssistantMessage>,
    error: Option<String>,
}

pub struct ChatStream {
    response: Response,
    unread: Vec<u8>,
}

impl LlmClient {
    pub fn new(
        base_url: &str,
        model: String,
        context_window: u32,
        read_timeout: Duration,
    ) -> Result<Self> {
        let http = Client::builder()
            .read_timeout(read_timeout)
            .build()
            .context("failed to build the HTTP client")?;
        Ok(Self {
            http,
            endpoint: format!("{}/api/chat", base_url.trim_end_matches('/')),
            model,
            context_window,
        })
    }

    pub async fn chat(&self, messages: &[Message], tools: &[ToolDefinition]) -> Result<ChatStream> {
        let request = ChatRequest {
            model: &self.model,
            messages,
            tools,
            stream: true,
            options: ModelOptions {
                num_ctx: self.context_window,
            },
        };
        let response = self
            .http
            .post(&self.endpoint)
            .json(&request)
            .send()
            .await
            .with_context(|| format!("failed to reach the model at {}", self.endpoint))?
            .error_for_status()
            .context("the model server returned an error")?;
        Ok(ChatStream {
            response,
            unread: Vec::new(),
        })
    }
}

impl ChatStream {
    pub async fn next_chunk(&mut self) -> Result<Option<AssistantMessage>> {
        while let Some(line) = self.next_line().await? {
            if line.trim_ascii().is_empty() {
                continue;
            }
            let chunk: ChatChunk =
                serde_json::from_slice(&line).context("failed to parse the model response")?;
            if let Some(error) = chunk.error {
                bail!("the model server returned an error: {error}");
            }
            if let Some(message) = chunk.message {
                return Ok(Some(message));
            }
        }
        Ok(None)
    }

    async fn next_line(&mut self) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(end) = self.unread.iter().position(|&byte| byte == LINE_SEPARATOR) {
                let line = self.unread.drain(..=end).collect();
                return Ok(Some(line));
            }
            let received = self
                .response
                .chunk()
                .await
                .context("the connection to the model was interrupted")?;
            match received {
                Some(bytes) => self.unread.extend_from_slice(&bytes),
                None if self.unread.is_empty() => return Ok(None),
                None => return Ok(Some(std::mem::take(&mut self.unread))),
            }
        }
    }
}
