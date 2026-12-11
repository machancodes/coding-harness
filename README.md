# rex-harness

A minimal agentic loop in Rust that talks to a model served by Ollama, with a ratatui terminal UI.

## Running

Configure the model in `.env`:

```
OLLAMA_BASE_URL=http://192.168.20.13:11434
OLLAMA_MODEL_NAME=gpt-oss:20b
OLLAMA_CONTEXT_WINDOW=32768
```

Then start the agent:

```sh
cargo run --release
```

Keys: Enter sends, ↑/↓ scroll, `y`/`n` answer approval prompts, Esc cancels the running turn (or quits when idle), Ctrl-C quits.

| Variable | Default |
|---|---|
| `OLLAMA_BASE_URL` | `http://localhost:11434` |
| `OLLAMA_MODEL_NAME` | `gpt-oss:20b` |
| `OLLAMA_CONTEXT_WINDOW` | `32768` |
| `AGENT_MAX_STEPS` | `20` |
| `AGENT_REQUEST_TIMEOUT_SECONDS` | `300` (longest wait between streamed chunks) |
| `AGENT_COMMAND_TIMEOUT_SECONDS` | `120` |
| `AGENT_COMMAND_OUTPUT_LIMIT_BYTES` | `32000` (per stream, sent to the model) |

## Plan: coding tools

Goal: give the agent a set of focused coding tools, each in its own file, decoupled from the agent and the UI, and pluggable from a single place.

### Architecture

```
main.rs ── build_toolbox()        ← the only place tools are plugged in
              │
              ▼
          Toolbox ── Vec<Box<dyn Tool>>
              │
   ┌──────────┼──────────────────────┐
   ▼          ▼                      ▼
 file tools   command tools          git tools
   │          │                      │
   └── Workspace (path sandbox)      │
              └── CommandRunner (timeout + capture)
```

### 1. Tool contract (`tools/mod.rs`)

```rust
pub trait Tool: Send {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters(&self) -> Value;
    fn requires_approval(&self) -> bool;
    fn execute(&self, arguments: &Value) -> Result<String>;
}

#[derive(Default)]
pub struct Toolbox { tools: Vec<Box<dyn Tool>> }

impl Toolbox {
    pub fn with(mut self, tool: impl Tool + 'static) -> Self {
        self.tools.push(Box::new(tool));
        self
    }
}
```

- `name` and `description` return `&str` instead of `&'static str`, so a tool can describe itself from config. `run_task` needs this to list its tasks.
- A tool gets its dependencies through its constructor, such as `ReadFile::new(workspace)`. It never reaches into global state.

### 2. Plugging tools in (`main.rs`)

```rust
fn build_toolbox(config: &Config) -> Result<Toolbox> {
    let workspace = Workspace::open(&config.workspace)?;
    let runner = CommandRunner::new(workspace.root(), config.command_timeout);
    let toolbox = Toolbox::default()
        .with(ListFiles::new(workspace.clone()))
        .with(SearchFiles::new(workspace.clone()))
        .with(ReadFile::new(workspace.clone()))
        .with(CreateFile::new(workspace.clone()))
        .with(WriteFile::new(workspace.clone()))
        .with(EditFile::new(workspace.clone()))
        .with(RunCommand::new(runner.clone()))
        .with(GitStatus::new(runner.clone()))
        .with(GitDiff::new(workspace, runner.clone()));
    Ok(match config.tasks.is_empty() {
        true => toolbox,
        false => toolbox.with(RunTask::new(config.tasks.clone(), runner)),
    })
}
```

Adding a tool means one new file plus one `.with(...)` line. Removing one means deleting the line.

### 3. Shared pieces

| Module | Job |
|---|---|
| `tools/workspace.rs` | `Workspace::resolve(path)`: joins the path to the root, resolves `..`, follows symlinks on the existing part of the path, and rejects anything outside the root. `display(path)` turns paths back into relative ones for output. |
| `tools/command_runner.rs` | `CommandRunner::run(Command)`: sets the working directory, closes stdin, captures stdout and stderr on reader threads so a full pipe can't stall the command, and kills the command at the timeout. Returns a `CommandReport` showing the exit code or "timed out", plus stdout and stderr. |
| `tools/file_system.rs` | `write_creating_parents(path, content)`, shared by `create_file` and `write_file`. |
| `truncation.rs` | `truncate_middle(text, max)` keeps the start and end of long output. The agent applies it to every tool result, so no tool has to remember to. The TUI uses it to shorten long tool arguments in the transcript. |

### 4. Tools, one file each

| Tool | Arguments | Approval | Notes |
|---|---|---|---|
| `list_files` | `path=".", max_depth=3` | no | Uses the `ignore` crate's directory walker, which respects `.gitignore` even without a git repo. Capped at 500 entries; directories get a trailing `/`. |
| `search_files` | `pattern, path=".", case_insensitive=false` | no | Regex search over the same walker. Returns `file:line: text`, capped at 100 matches with each matching line cut to 200 characters. Skips binary files. |
| `read_file` | `path, offset=1, limit=400` | no | Output has numbered lines and a header like `src/main.rs (lines 1-400 of 812)`. When more remains, it adds "call read_file with offset 401 to continue". |
| `create_file` | `path, content` | no | Fails if the file already exists. It can't destroy anything, so it skips approval. |
| `write_file` | `path, content` | yes | Replaces the whole file. Its description steers the model toward `edit_file`. |
| `edit_file` | `path, old_string, new_string` | yes | `old_string` must appear exactly once. Errors tell the model what to do next: "not found, read the file again" or "appears 3 times, include more surrounding lines". |
| `run_command` | `command` | yes | `sh -c` through `CommandRunner`. |
| `run_task` | `task` (one of the configured names) | no | Runs fixed commands from config, so it's safe to auto-approve. Only registered when tasks are configured. |
| `git_status` | none | no | `git status --short --branch` |
| `git_diff` | `path?, staged=false` | no | The path goes through `Workspace` first. |

### 5. Configuration additions

```
AGENT_WORKSPACE=.
AGENT_MAX_TOOL_OUTPUT_CHARS=16000
AGENT_COMMAND_TIMEOUT_SECONDS=120
AGENT_TASKS="check=cargo check;test=cargo test;lint=cargo clippy --all-targets"
```

- `AGENT_WORKSPACE` is the sandbox root.
- `AGENT_MAX_TOOL_OUTPUT_CHARS` caps each tool result, about 4K tokens at the default.
- `AGENT_TASKS` is parsed into `Vec<ProjectTask { name, command }>`, with a clear error for any entry missing `=`. A command can't contain `;`, because that separates tasks.

### 6. Agent changes

- `Agent::new` takes an `AgentLimits { max_steps, max_tool_output_chars }` and truncates every tool result.
- The system prompt spells out the workflow: explore (`list_files`, `search_files`), read, edit with `edit_file` and an exact `old_string`, check with `run_task`, review with `git_diff`, then summarize.

### Design rules

- Each tool does one thing, with its own argument struct and a single `execute`.
- Tools only know the shared pieces they're given in their constructor. The agent and the TUI know nothing about specific tools.
- Safety lives in one place each: `Workspace` for paths, `CommandRunner` for processes, the agent for output size, and `requires_approval` per tool.
- Tool errors go back to the model as text it can act on instead of crashing the loop.

### Dependencies

`ignore` (directory walking that respects `.gitignore`), `regex` (search), `wait-timeout` (command timeouts).

### Known gaps

- On timeout, `CommandRunner` kills only the direct child. A background process the command started could keep running. Fixing that properly means killing the whole process group, which needs platform-specific code.

### Suggested order

1. Shared pieces: `Workspace`, `truncation`, `Toolbox::with`, and the `&str` change to the trait.
2. File tools: `list_files`, `search_files`, `read_file`, `create_file`, `write_file`, `edit_file`.
3. Command tools: `CommandRunner`, `run_command`, `run_task`.
4. Git tools: `git_status`, `git_diff`.
5. Agent limits and the new system prompt.
