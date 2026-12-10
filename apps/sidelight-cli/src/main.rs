//! sidelight-cli: Sidelight's signing, account and device tools on the command line.

mod commands;

use clap::Parser;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    sidelight_utils::log_mask::init_logging("debug");
    let _ = rustls::crypto::ring::default_provider().install_default();
    commands::run(commands::Cli::parse()).await
}
