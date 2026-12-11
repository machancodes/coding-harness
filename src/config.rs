use std::env;
use std::time::Duration;

use anyhow::{Context, Result};

const DEFAULT_BASE_URL: &str = "http://localhost:11434";
const DEFAULT_MODEL: &str = "gpt-oss:20b";
const DEFAULT_CONTEXT_WINDOW: u32 = 32768;
const DEFAULT_MAX_STEPS: usize = 20;
const DEFAULT_REQUEST_TIMEOUT_SECONDS: u64 = 300;
const DEFAULT_COMMAND_TIMEOUT_SECONDS: u64 = 120;
const DEFAULT_COMMAND_OUTPUT_LIMIT_BYTES: usize = 32_000;

pub struct Config {
    pub base_url: String,
    pub model: String,
    pub context_window: u32,
    pub max_steps: usize,
    pub request_timeout: Duration,
    pub command_timeout: Duration,
    pub command_output_limit: usize,
}

impl Config {
    pub fn load() -> Result<Self> {
        load_env_file()?;
        Ok(Self {
            base_url: env::var("OLLAMA_BASE_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_string()),
            model: env::var("OLLAMA_MODEL_NAME").unwrap_or_else(|_| DEFAULT_MODEL.to_string()),
            context_window: parse_env("OLLAMA_CONTEXT_WINDOW", DEFAULT_CONTEXT_WINDOW)?,
            max_steps: parse_env("AGENT_MAX_STEPS", DEFAULT_MAX_STEPS)?,
            request_timeout: Duration::from_secs(parse_env(
                "AGENT_REQUEST_TIMEOUT_SECONDS",
                DEFAULT_REQUEST_TIMEOUT_SECONDS,
            )?),
            command_timeout: Duration::from_secs(parse_env(
                "AGENT_COMMAND_TIMEOUT_SECONDS",
                DEFAULT_COMMAND_TIMEOUT_SECONDS,
            )?),
            command_output_limit: parse_env(
                "AGENT_COMMAND_OUTPUT_LIMIT_BYTES",
                DEFAULT_COMMAND_OUTPUT_LIMIT_BYTES,
            )?,
        })
    }
}

fn load_env_file() -> Result<()> {
    match dotenvy::dotenv() {
        Ok(_) => Ok(()),
        Err(error) if error.not_found() => Ok(()),
        Err(error) => Err(error).context("failed to load the .env file"),
    }
}

fn parse_env<T>(name: &str, default: T) -> Result<T>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    match env::var(name) {
        Ok(value) => value
            .parse()
            .with_context(|| format!("{name} has an invalid value: {value}")),
        Err(_) => Ok(default),
    }
}
