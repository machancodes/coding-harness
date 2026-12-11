use std::time::Duration;

use anyhow::Result;
use rex_harness::harness::{RunCommand, Tool, Turn, TurnId};
use serde_json::json;
use tokio::sync::mpsc;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const OUTPUT_LIMIT_BYTES: usize = 1_000;
const EVENT_BUFFER_SIZE: usize = 16;

#[tokio::test]
async fn reports_exit_code_and_output_of_a_successful_command() -> Result<()> {
    let (events, _received_events) = mpsc::channel(EVENT_BUFFER_SIZE);
    let turn = Turn::new(TurnId::first(), events);
    let run_command = RunCommand::new(COMMAND_TIMEOUT, OUTPUT_LIMIT_BYTES);

    let report = run_command
        .execute(&json!({ "command": "echo hello" }), &turn)
        .await?;

    assert_eq!(report, "exit code: 0\nstdout:\nhello\n\nstderr:\n");
    Ok(())
}
