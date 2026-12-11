use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::fs;

use super::Tool;
use crate::harness::turn::Turn;

pub struct WriteFile;

#[derive(Deserialize)]
struct Arguments {
    path: String,
    content: String,
}

#[async_trait]
impl Tool for WriteFile {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Create or overwrite a text file with the given content."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path of the file to write." },
                "content": { "type": "string", "description": "Full content of the file." }
            },
            "required": ["path", "content"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    async fn execute(&self, arguments: &Value, _turn: &Turn) -> Result<String> {
        let arguments: Arguments =
            Arguments::deserialize(arguments).context("invalid arguments for write_file")?;
        fs::write(&arguments.path, &arguments.content)
            .await
            .with_context(|| format!("failed to write {}", arguments.path))?;
        Ok(format!(
            "Wrote {} bytes to {}",
            arguments.content.len(),
            arguments.path
        ))
    }
}
