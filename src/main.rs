use rex_harness::config::Config;
use rex_harness::harness::{
    Agent, FindFiles, LlmClient, ReadFile, RunCommand, Session, Toolbox, WriteFile,
};
use rex_harness::tui;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::load()?;
    let client = LlmClient::new(
        &config.base_url,
        config.model,
        config.context_window,
        config.request_timeout,
    )?;
    let toolbox = Toolbox::new(vec![
        Box::new(ReadFile),
        Box::new(WriteFile),
        Box::new(RunCommand::new(
            config.command_timeout,
            config.command_output_limit,
        )),
        Box::new(FindFiles::new(
            config.command_timeout,
            config.command_output_limit,
        )),
    ]);
    let agent = Agent::new(client, toolbox, config.max_steps);
    let (session, harness_events) = Session::start(agent);
    tui::run(session, harness_events).await
}
