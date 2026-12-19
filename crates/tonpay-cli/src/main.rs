mod cli;
mod client;
mod commands;
mod config;
mod logging;

use anyhow::Result;
use clap::Parser;

use crate::cli::{Cli, Command};
use crate::config::AppConfig;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    logging::init_logging(cli.json_logs);

    match cli.command {
        Command::Serve { enable_ui } => {
            let cfg = AppConfig::load(&cli.config)?;
            commands::serve::run_serve(cfg, enable_ui).await
        }
        Command::Init {
            output_dir,
            passphrase,
            subwallet_id,
            force,
        } => commands::init::run_init(&output_dir, &passphrase, subwallet_id, force),
        Command::Keygen {
            output,
            passphrase,
            subwallet_id,
        } => {
            commands::init::run_keygen(&output, &passphrase, subwallet_id, false)?;
            Ok(())
        }
        Command::Status { api_url, api_key } => {
            commands::ops::run_status(&cli.config, api_url, api_key).await
        }
        Command::Batches { action } => commands::ops::run_batches(&cli.config, action).await,
        Command::Drain { api_url, api_key } => {
            commands::ops::run_drain(&cli.config, api_url, api_key).await
        }
        Command::Webhooks { action } => commands::ops::run_webhooks(&cli.config, action).await,
        Command::Validate => {
            let cfg = AppConfig::load(&cli.config)?;
            println!(
                "Configuration valid: bind={}, db={}, payin={}, payout={}",
                cfg.server.bind_addr,
                cfg.database.url,
                cfg.payin.is_some(),
                cfg.payout.is_some()
            );
            Ok(())
        }
    }
}
