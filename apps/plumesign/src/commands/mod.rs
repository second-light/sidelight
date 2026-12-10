//! The commands, one module each, and what several of them need: the data folder, the saved sign-in and the team.

use std::{env, fs, path::PathBuf};

use anyhow::{Result, anyhow};
use clap::{Parser, Subcommand};
use dialoguer::Select;
use plume_core::{AnisetteConfiguration, developer::DeveloperSession};
use plume_store::AccountStore;

pub mod account;
pub mod check;
pub mod device;
pub mod macho;
pub mod sign;

#[derive(Parser)]
#[command(
    version,
    about = "iOS code signing and inspection tool",
    disable_help_subcommand = true,
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sign an iOS app bundle with certificate and provisioning profile
    Sign(sign::SignArgs),
    /// Inspect Mach-O binaries
    MachO(macho::MachArgs),
    /// Manage Apple Developer account authentication
    Account(account::AccountArgs),
    /// Device management commands
    Device(device::DeviceArgs),
    /// Health checks of Apple's sign-in and developer services (docs/apple-changes.md)
    Check(check::CheckArgs),
}

pub async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Sign(args) => sign::execute(args).await,
        Command::MachO(args) => macho::execute(args).await,
        Command::Account(args) => account::execute(args).await,
        Command::Device(args) => device::execute(args).await,
        Command::Check(args) => check::execute(args).await,
    }
}

/// Sidelight's data folder, made if it isn't there: `%APPDATA%` on Windows, else `$XDG_CONFIG_HOME` or `~/.config`.
/// Impactor's folder stands in until Sidelight's first launch has moved it.
pub fn data_folder() -> PathBuf {
    let parent = |name: &str| env::var(name).map(PathBuf::from);
    let base = match cfg!(windows) {
        true => parent("APPDATA").expect("APPDATA is not set"),
        false => parent("XDG_CONFIG_HOME")
            .unwrap_or_else(|_| parent("HOME").expect("HOME is not set").join(".config")),
    };
    let (sidelight, impactor) = (base.join("Sidelight"), base.join("PlumeImpactor"));
    let folder = match !sidelight.exists() && impactor.is_dir() {
        true => impactor,
        false => sidelight,
    };
    let _ = fs::create_dir_all(&folder);
    folder
}

pub fn anisette() -> AnisetteConfiguration {
    AnisetteConfiguration::default().set_configuration_path(data_folder())
}

pub async fn saved_accounts() -> Result<AccountStore> {
    Ok(AccountStore::load(&Some(data_folder().join("accounts.json"))).await?)
}

/// The developer services of the account in use, through its saved token (no password asked).
pub async fn signed_in() -> Result<DeveloperSession> {
    let accounts = saved_accounts().await?;
    let account = accounts
        .selected_account()
        .ok_or_else(|| anyhow!("No account selected. Please login first using 'plumesign account login'"))?;
    log::info!("Restoring session for {}...", account.email());
    let token = account.xcode_gs_token().clone();
    Ok(DeveloperSession::new(account.adsid().clone(), token, anisette()).await?)
}

/// The account's only team, or the one picked from its list.
pub async fn pick_team(session: &DeveloperSession) -> Result<String> {
    let teams = session.qh_list_teams().await?.teams;
    if let [team] = teams.as_slice() {
        return Ok(team.team_id.clone());
    }
    let names: Vec<_> = teams.iter().map(|t| format!("{} ({})", t.name, t.team_id)).collect();
    let picked = Select::new().items(&names).default(0).interact()?;
    Ok(teams[picked].team_id.clone())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    /// clap's own checks of every command and option; a debug build otherwise makes them only on the command run.
    #[test]
    fn every_command_is_well_formed() {
        super::Cli::command().debug_assert();
    }
}
