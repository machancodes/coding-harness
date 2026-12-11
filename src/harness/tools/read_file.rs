use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::fs;

use super::Tool;
use crate::harness::turn::Turn;

pub struct ReadFile;

#[derive(Deserialize)]
struct Arguments {
    path: String,
}

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &'static str {
        "read_file"
    }

    fn description(&self) -> &'static str {
        "Read the contents of a text file."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path of the file to read." }
            },
            "required": ["path"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    async fn execute(&self, arguments: &Value, _turn: &Turn) -> Result<String> {
        let arguments: Arguments =
            Arguments::deserialize(arguments).context("invalid arguments for read_file")?;
        fs::read_to_string(&arguments.path)
            .await
            .with_context(|| format!("failed to read {}", arguments.path))
    }
}
