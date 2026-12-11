use anyhow::Result;
use futures::future::try_join_all;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Mutex;

use super::plan::{ErrorPolicy, ExecutionPlan, PlannedCall};
use super::reference::{referenceable_result, resolve_references, CallResults};
use super::tools::Toolbox;
use super::turn::Turn;

pub struct PlanExecutor<'a> {
    toolbox: &'a Toolbox,
    turn: &'a Turn,
    approval_gate: Mutex<()>,
}

#[derive(Serialize)]
pub struct CallReport {
    id: String,
    tool: String,
    status: CallStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum CallStatus {
    Succeeded,
    Failed,
    Skipped,
}

enum ToolOutcome {
    Succeeded(String),
    Failed(String),
}

impl CallReport {
    fn completed(call: PlannedCall, outcome: ToolOutcome) -> Self {
        let (status, output) = match outcome {
            ToolOutcome::Succeeded(output) => (CallStatus::Succeeded, output),
            ToolOutcome::Failed(output) => (CallStatus::Failed, output),
        };
        Self {
            id: call.id,
            tool: call.tool,
            status,
            output: Some(output),
        }
    }

    fn skipped(call: PlannedCall) -> Self {
        Self {
            id: call.id,
            tool: call.tool,
            status: CallStatus::Skipped,
            output: None,
        }
    }

    fn failed(&self) -> bool {
        self.status == CallStatus::Failed
    }

    fn successful_output(&self) -> Option<&str> {
        match self.status {
            CallStatus::Succeeded => self.output.as_deref(),
            CallStatus::Failed | CallStatus::Skipped => None,
        }
    }
}

impl<'a> PlanExecutor<'a> {
    pub fn new(toolbox: &'a Toolbox, turn: &'a Turn) -> Self {
        Self {
            toolbox,
            turn,
            approval_gate: Mutex::new(()),
        }
    }

    pub async fn run(&self, plan: ExecutionPlan) -> Result<Vec<CallReport>> {
        let mut reports = Vec::new();
        let mut results = CallResults::new();
        let mut halted = false;
        for stage in plan.stages {
            if halted {
                reports.extend(stage.calls.into_iter().map(CallReport::skipped));
                continue;
            }
            let stage_reports = self.run_stage(stage.calls, &results).await?;
            record_successful_results(&stage_reports, &mut results);
            halted =
                stage.on_error == ErrorPolicy::Stop && stage_reports.iter().any(CallReport::failed);
            reports.extend(stage_reports);
        }
        Ok(reports)
    }

    async fn run_stage(
        &self,
        calls: Vec<PlannedCall>,
        results: &CallResults,
    ) -> Result<Vec<CallReport>> {
        try_join_all(calls.into_iter().map(|call| self.run_call(call, results))).await
    }

    async fn run_call(&self, call: PlannedCall, results: &CallResults) -> Result<CallReport> {
        let input = match resolve_references(&call.input, results) {
            Ok(input) => input,
            Err(error) => {
                let outcome = ToolOutcome::Failed(format!("Error: {error:#}"));
                return Ok(CallReport::completed(call, outcome));
            }
        };
        let outcome = self.run_tool(&call.tool, &input).await?;
        Ok(CallReport::completed(call, outcome))
    }

    async fn run_tool(&self, tool_name: &str, input: &Value) -> Result<ToolOutcome> {
        let Some(tool) = self.toolbox.find(tool_name) else {
            return Ok(ToolOutcome::Failed(format!("Unknown tool: {tool_name}")));
        };
        if tool.requires_approval() && !self.request_approval(tool_name).await? {
            return Ok(ToolOutcome::Failed(
                "The user denied this tool call.".to_string(),
            ));
        }

        Ok(match tool.execute(input, self.turn).await {
            Ok(output) => ToolOutcome::Succeeded(output),
            Err(error) => ToolOutcome::Failed(format!("Error: {error:#}")),
        })
    }

    async fn request_approval(&self, tool_name: &str) -> Result<bool> {
        let _one_approval_at_a_time = self.approval_gate.lock().await;
        self.turn.request_approval(tool_name).await
    }
}

fn record_successful_results(reports: &[CallReport], results: &mut CallResults) {
    for report in reports {
        if let Some(output) = report.successful_output() {
            results.insert(report.id.clone(), referenceable_result(output));
        }
    }
}
