mod find_files;
mod read_file;
mod run_command;
mod write_file;

use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;

use super::turn::Turn;

pub use find_files::FindFiles;
pub use read_file::ReadFile;
pub use run_command::RunCommand;
pub use write_file::WriteFile;

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn parameters(&self) -> Value;
    fn requires_approval(&self) -> bool;
    async fn execute(&self, arguments: &Value, turn: &Turn) -> Result<String>;
}

pub struct Toolbox {
    tools: Vec<Box<dyn Tool>>,
}

impl Toolbox {
    pub fn new(tools: Vec<Box<dyn Tool>>) -> Self {
        Self { tools }
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.tools.iter().map(|tool| tool.name()).collect()
    }

    pub fn catalog(&self) -> String {
        self.tools
            .iter()
            .map(|tool| {
                format!(
                    "- {}: {} Input schema: {}\n",
                    tool.name(),
                    tool.description(),
                    tool.parameters()
                )
            })
            .collect()
    }

    pub fn find(&self, name: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|tool| tool.name() == name)
            .map(|tool| tool.as_ref())
    }
}
