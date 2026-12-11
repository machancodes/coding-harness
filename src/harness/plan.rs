use std::collections::HashSet;

use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use super::message::ToolDefinition;
use super::reference::{references_in, Reference};

pub const EXECUTE_TOOL_NAME: &str = "execute";
const EXECUTE_TOOL_DESCRIPTION: &str = "Run tool calls as ordered stages. \
Stages run one after another; calls within a stage run in parallel. \
A call may use output from any EARLIER stage via {\"$ref\": \"call_id.path\"}. \
Use a single stage with a single call for a simple tool call.";
const CALL_INPUT_DESCRIPTION: &str = "The tool's normal input. \
Any value may be {\"$ref\": \"call_id.path\"} pointing to an earlier stage.";
const ON_ERROR_DESCRIPTION: &str = "stop: if any call in this stage fails, skip all later stages.";
const MIN_STAGES: usize = 1;
const MAX_STAGES: usize = 10;
const MIN_CALLS_PER_STAGE: usize = 1;
const MAX_CALLS_PER_STAGE: usize = 10;
const CALL_ID_PATTERN: &str = "^[a-z][a-z0-9_]*$";

#[derive(Debug, Deserialize)]
pub struct ExecutionPlan {
    pub stages: Vec<Stage>,
}

#[derive(Debug, Deserialize)]
pub struct Stage {
    pub calls: Vec<PlannedCall>,
    #[serde(default)]
    pub on_error: ErrorPolicy,
}

#[derive(Debug, Deserialize)]
pub struct PlannedCall {
    pub id: String,
    pub tool: String,
    pub input: Value,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorPolicy {
    #[default]
    Stop,
    Continue,
}

pub fn execute_tool_definition(tool_names: &[&str]) -> ToolDefinition {
    ToolDefinition::function(
        EXECUTE_TOOL_NAME,
        EXECUTE_TOOL_DESCRIPTION,
        execute_parameters(tool_names),
    )
}

fn execute_parameters(tool_names: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": {
            "stages": {
                "type": "array",
                "minItems": MIN_STAGES,
                "maxItems": MAX_STAGES,
                "items": {
                    "type": "object",
                    "properties": {
                        "calls": {
                            "type": "array",
                            "minItems": MIN_CALLS_PER_STAGE,
                            "maxItems": MAX_CALLS_PER_STAGE,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": { "type": "string", "pattern": CALL_ID_PATTERN },
                                    "tool": { "type": "string", "enum": tool_names },
                                    "input": { "type": "object", "description": CALL_INPUT_DESCRIPTION }
                                },
                                "required": ["id", "tool", "input"]
                            }
                        },
                        "on_error": {
                            "type": "string",
                            "enum": ["stop", "continue"],
                            "default": "stop",
                            "description": ON_ERROR_DESCRIPTION
                        }
                    },
                    "required": ["calls"]
                }
            }
        },
        "required": ["stages"]
    })
}

impl ExecutionPlan {
    pub fn parse(arguments: &Value, tool_names: &[&str]) -> Result<Self> {
        let plan = Self::deserialize(arguments)
            .with_context(|| format!("invalid arguments for {EXECUTE_TOOL_NAME}"))?;
        plan.validate(tool_names)?;
        Ok(plan)
    }

    fn validate(&self, tool_names: &[&str]) -> Result<()> {
        ensure!(
            (MIN_STAGES..=MAX_STAGES).contains(&self.stages.len()),
            "a plan must have between {MIN_STAGES} and {MAX_STAGES} stages"
        );
        let mut earlier_ids = HashSet::new();
        for stage in &self.stages {
            stage.validate(tool_names, &earlier_ids)?;
            stage.claim_ids(&mut earlier_ids)?;
        }
        Ok(())
    }
}

impl Stage {
    fn validate(&self, tool_names: &[&str], earlier_ids: &HashSet<&str>) -> Result<()> {
        ensure!(
            (MIN_CALLS_PER_STAGE..=MAX_CALLS_PER_STAGE).contains(&self.calls.len()),
            "a stage must have between {MIN_CALLS_PER_STAGE} and {MAX_CALLS_PER_STAGE} calls"
        );
        for call in &self.calls {
            call.validate(tool_names, earlier_ids)?;
        }
        Ok(())
    }

    fn claim_ids<'a>(&'a self, earlier_ids: &mut HashSet<&'a str>) -> Result<()> {
        for call in &self.calls {
            ensure!(
                earlier_ids.insert(&call.id),
                "call id {} is used more than once",
                call.id
            );
        }
        Ok(())
    }
}

impl PlannedCall {
    fn validate(&self, tool_names: &[&str], earlier_ids: &HashSet<&str>) -> Result<()> {
        ensure!(
            is_valid_call_id(&self.id),
            "call id {} must match {CALL_ID_PATTERN}",
            self.id
        );
        ensure!(
            tool_names.contains(&self.tool.as_str()),
            "unknown tool {} in call {}",
            self.tool,
            self.id
        );
        ensure!(
            self.input.is_object(),
            "the input of call {} must be an object",
            self.id
        );
        self.validate_references(earlier_ids)
    }

    fn validate_references(&self, earlier_ids: &HashSet<&str>) -> Result<()> {
        for text in references_in(&self.input) {
            let reference = Reference::parse(text)?;
            ensure!(
                earlier_ids.contains(reference.call_id),
                "call {} references {}, which is not a call in an earlier stage",
                self.id,
                reference.call_id
            );
        }
        Ok(())
    }
}

fn is_valid_call_id(id: &str) -> bool {
    let mut characters = id.chars();
    let starts_with_lowercase_letter = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase());
    starts_with_lowercase_letter
        && characters.all(|rest| rest.is_ascii_lowercase() || rest.is_ascii_digit() || rest == '_')
}
