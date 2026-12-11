use std::process::{Output, Stdio};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::process::Command;
use tokio::time;

use super::Tool;
use crate::harness::turn::Turn;

const FIND_PROGRAM: &str = "find";
const DEFAULT_SEARCH_ROOT: &str = ".";
const EXCLUDED_DIRECTORIES: [&str; 3] = [".git", "target", "node_modules"];

pub struct FindFiles {
    timeout: Duration,
    output_limit_bytes: usize,
}

#[derive(Deserialize)]
struct Arguments {
    name: String,
    path: Option<String>,
    #[serde(default)]
    case_insensitive: bool,
}

impl FindFiles {
    pub fn new(timeout: Duration, output_limit_bytes: usize) -> Self {
        Self {
            timeout,
            output_limit_bytes,
        }
    }

    fn build_command(arguments: &Arguments, root: &str) -> Command {
        let mut command = Command::new(FIND_PROGRAM);
        command.arg(root);
        Self::add_excluded_directories(&mut command);
        let name_test = if arguments.case_insensitive {
            "-iname"
        } else {
            "-name"
        };
        command
            .args(["-type", "f", name_test])
            .arg(&arguments.name)
            .arg("-print")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    fn add_excluded_directories(command: &mut Command) {
        command.arg("(");
        for (index, directory) in EXCLUDED_DIRECTORIES.iter().enumerate() {
            if index > 0 {
                command.arg("-o");
            }
            command.args(["-name", directory]);
        }
        command.args([")", "-prune", "-o"]);
    }

    fn describe(&self, output: Output, name: &str, root: &str) -> Result<String> {
        if !output.status.success() {
            bail!(
                "find failed: {}",
                String::from_utf8_lossy(&output.stderr).trim_end()
            );
        }
        let paths = String::from_utf8_lossy(&output.stdout).into_owned();
        if paths.is_empty() {
            return Ok(format!("No files named {name} found under {root}"));
        }
        Ok(limit_output(paths, self.output_limit_bytes))
    }
}

#[async_trait]
impl Tool for FindFiles {
    fn name(&self) -> &'static str {
        "find_files"
    }

    fn description(&self) -> &'static str {
        "Find files by name recursively with find and return their paths. Use this to check whether a file exists or to locate it."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "File name or glob matched against the file name only, for example llm.rs or *.toml." },
                "path": { "type": "string", "description": "Directory to search. Defaults to the current directory." },
                "case_insensitive": { "type": "boolean", "description": "Ignore letter case when matching. Defaults to false." }
            },
            "required": ["name"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    async fn execute(&self, arguments: &Value, _turn: &Turn) -> Result<String> {
        let arguments: Arguments =
            Arguments::deserialize(arguments).context("invalid arguments for find_files")?;
        if arguments.name.trim().is_empty() {
            bail!("find_files needs a non-empty name");
        }
        let root = search_root(arguments.path.as_deref());
        let search = Self::build_command(&arguments, root).output();
        match time::timeout(self.timeout, search).await {
            Ok(output) => {
                let output = output.context("failed to run find")?;
                self.describe(output, &arguments.name, root)
            }
            Err(_elapsed) => Ok(format!(
                "The search was stopped after {} seconds without finishing.",
                self.timeout.as_secs()
            )),
        }
    }
}

fn search_root(requested_path: Option<&str>) -> &str {
    requested_path
        .filter(|path| !path.trim().is_empty())
        .unwrap_or(DEFAULT_SEARCH_ROOT)
}

fn limit_output(mut text: String, limit_bytes: usize) -> String {
    if text.len() <= limit_bytes {
        return text;
    }
    let mut cut = limit_bytes;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    format!("{text}\n[output truncated at {limit_bytes} bytes, narrow the search]")
}
