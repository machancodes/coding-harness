use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::time;

use super::Tool;
use crate::harness::events::EventKind;
use crate::harness::turn::Turn;

const LINE_SEPARATOR: u8 = b'\n';

pub struct RunCommand {
    timeout: Duration,
    output_limit_bytes: usize,
}

#[derive(Deserialize)]
struct Arguments {
    command: String,
}

struct CommandReport {
    status: ExitStatus,
    stdout: CapturedOutput,
    stderr: CapturedOutput,
}

struct CapturedOutput {
    text: String,
    limit_bytes: usize,
    truncated: bool,
}

impl RunCommand {
    pub fn new(timeout: Duration, output_limit_bytes: usize) -> Self {
        Self {
            timeout,
            output_limit_bytes,
        }
    }

    async fn stream_lines(
        &self,
        pipe: impl AsyncRead + Unpin,
        turn: &Turn,
    ) -> Result<CapturedOutput> {
        let mut reader = BufReader::new(pipe);
        let mut captured = CapturedOutput::new(self.output_limit_bytes);
        let mut raw_line = Vec::new();
        while reader
            .read_until(LINE_SEPARATOR, &mut raw_line)
            .await
            .context("failed to read the command output")?
            > 0
        {
            let line = String::from_utf8_lossy(&raw_line).trim_end().to_string();
            raw_line.clear();
            captured.push_line(&line);
            turn.emit(EventKind::ToolOutput(line)).await?;
        }
        Ok(captured)
    }
}

#[async_trait]
impl Tool for RunCommand {
    fn name(&self) -> &'static str {
        "run_command"
    }

    fn description(&self) -> &'static str {
        "Run a shell command and return its exit code, standard output and standard error."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "Shell command to run." }
            },
            "required": ["command"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    async fn execute(&self, arguments: &Value, turn: &Turn) -> Result<String> {
        let arguments: Arguments =
            Arguments::deserialize(arguments).context("invalid arguments for run_command")?;
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(&arguments.command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("failed to run {}", arguments.command))?;
        let stdout = child.stdout.take().context("the command has no stdout")?;
        let stderr = child.stderr.take().context("the command has no stderr")?;

        let run_to_completion = async {
            let (stdout, stderr) = tokio::try_join!(
                self.stream_lines(stdout, turn),
                self.stream_lines(stderr, turn),
            )?;
            let status = child
                .wait()
                .await
                .context("failed to wait for the command")?;
            anyhow::Ok(CommandReport {
                status,
                stdout,
                stderr,
            })
        };

        let outcome = time::timeout(self.timeout, run_to_completion).await;
        match outcome {
            Ok(report) => Ok(report?.describe()),
            Err(_elapsed) => {
                child.kill().await.context("failed to stop the command")?;
                Ok(format!(
                    "The command was stopped after {} seconds without finishing.",
                    self.timeout.as_secs()
                ))
            }
        }
    }
}

impl CommandReport {
    fn describe(self) -> String {
        let exit_code = self.status.code().map_or_else(
            || "terminated by signal".to_string(),
            |code| code.to_string(),
        );
        format!(
            "exit code: {exit_code}\nstdout:\n{}\nstderr:\n{}",
            self.stdout.into_text(),
            self.stderr.into_text()
        )
    }
}

impl CapturedOutput {
    fn new(limit_bytes: usize) -> Self {
        Self {
            text: String::new(),
            limit_bytes,
            truncated: false,
        }
    }

    fn push_line(&mut self, line: &str) {
        if self.text.len() + line.len() >= self.limit_bytes {
            self.truncated = true;
            return;
        }
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn into_text(self) -> String {
        if self.truncated {
            format!(
                "{}[output truncated at {} bytes]",
                self.text, self.limit_bytes
            )
        } else {
            self.text
        }
    }
}
