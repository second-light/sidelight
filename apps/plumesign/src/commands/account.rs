//! `plumesign account`: signing in and out, the saved accounts, and what the developer account holds.

use std::io::{self, IsTerminal, Write};

use anyhow::{Result, anyhow};
use clap::{Args, Subcommand};
use dialoguer::{Password, Select};
use plume_core::auth::{Account, TwoFactorAction, TwoFactorMethod, TwoFactorRequest};
use plume_core::developer::DeveloperSession;

use super::{anisette, pick_team, saved_accounts, signed_in};

#[derive(Args)]
#[command(arg_required_else_help = true)]
pub struct AccountArgs {
    #[command(subcommand)]
    command: AccountCommand,
}

#[derive(Subcommand)]
enum AccountCommand {
    /// Login to Apple Developer account
    Login(LoginArgs),
    /// Logout from Apple Developer account
    Logout,
    /// List all saved accounts
    List,
    /// Switch to a different account
    Switch(SwitchArgs),
    /// List certificates for a team
    Certificates(CertificatesArgs),
    /// List devices registered to the account
    Devices(DevicesArgs),
    /// Register a new device
    RegisterDevice(RegisterDeviceArgs),
    /// List all app IDs for a team
    AppIds(AppIdsArgs),
}

#[derive(Args)]
#[command(arg_required_else_help = true)]
struct LoginArgs {
    /// Apple ID email
    #[arg(short = 'u', long = "username", value_name = "EMAIL")]
    username: Option<String>,
    /// Password (will prompt if not provided)
    #[arg(short = 'p', long = "password", value_name = "PASSWORD")]
    password: Option<String>,
}

#[derive(Args)]
struct SwitchArgs {
    /// Email of the account to switch to
    #[arg(value_name = "EMAIL", required = true)]
    email: String,
}

#[derive(Args)]
struct CertificatesArgs {
    /// Team ID to list certificates for
    #[arg(short = 't', long = "team", value_name = "TEAM_ID")]
    team_id: Option<String>,
    /// Filter by certificate type (development, distribution)
    #[arg(long = "type", value_name = "TYPE")]
    cert_type: Option<String>,
}

#[derive(Args)]
struct DevicesArgs {
    /// Team ID to list devices for
    #[arg(short = 't', long = "team", value_name = "TEAM_ID")]
    team_id: Option<String>,
    /// Filter by device platform (ios, tvos, watchos)
    #[arg(long = "platform", value_name = "PLATFORM")]
    platform: Option<String>,
}

#[derive(Args)]
struct RegisterDeviceArgs {
    /// Team ID to list devices for
    #[arg(short = 't', long = "team", value_name = "TEAM_ID")]
    team_id: Option<String>,
    /// Device UDID
    #[arg(short = 'u', long = "udid", value_name = "UDID", required = true)]
    udid: String,
    /// Device name
    #[arg(short = 'n', long = "name", value_name = "NAME", required = true)]
    name: String,
}

#[derive(Args)]
struct AppIdsArgs {
    /// Team ID to list app IDs for
    #[arg(short = 't', long = "team", value_name = "TEAM_ID")]
    team_id: Option<String>,
}

pub async fn execute(args: AccountArgs) -> Result<()> {
    match args.command {
        AccountCommand::Login(args) => login(args).await,
        AccountCommand::Logout => logout().await,
        AccountCommand::List => list().await,
        AccountCommand::Switch(args) => switch(&args.email).await,
        AccountCommand::Certificates(args) => {
            let (session, team) = with_team(args.team_id).await?;
            let mut certificates = session.qh_list_certs(&team).await?.certificates;
            certificates.retain(|c| passes(&args.cert_type, c.cert_type.as_ref().map(|t| t.name.as_str())));
            log::info!("{certificates:#?}");
            Ok(())
        }
        AccountCommand::Devices(args) => {
            let (session, team) = with_team(args.team_id).await?;
            let mut devices = session.qh_list_devices(&team).await?.devices;
            devices.retain(|d| passes(&args.platform, Some(&d.device_platform)));
            devices.iter().for_each(|d| plume_utils::log_mask::hide(&d.name));
            log::info!("{devices:#?}");
            Ok(())
        }
        AccountCommand::RegisterDevice(args) => {
            let (session, team) = with_team(args.team_id).await?;
            let device = session.qh_add_device(&team, &args.name, &args.udid).await?.device;
            log::info!("{device:#?}");
            Ok(())
        }
        AccountCommand::AppIds(args) => {
            let (session, team) = with_team(args.team_id).await?;
            log::info!("{:#?}", session.v1_list_app_ids(&team, None).await?.data);
            Ok(())
        }
    }
}

/// The saved sign-in, and the team given or else picked.
async fn with_team(team: Option<String>) -> Result<(DeveloperSession, String)> {
    let session = signed_in().await?;
    let team = match team {
        Some(team) => team,
        None => pick_team(&session).await?,
    };
    Ok((session, team))
}

/// A `--type` or `--platform` filter: none given, or its word is one of the value's, case ignored.
fn passes(filter: &Option<String>, value: Option<&str>) -> bool {
    let Some(filter) = filter else { return true };
    let mut words = value.unwrap_or_default().split(|c: char| !c.is_alphanumeric());
    words.any(|word| word.eq_ignore_ascii_case(filter))
}

/// A line typed by the user, trimmed; `None` once the input has ended.
fn read_line() -> io::Result<Option<String>> {
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line)?;
    Ok((read > 0).then(|| line.trim().to_string()))
}

async fn login(args: LoginArgs) -> Result<()> {
    let anisette = anisette();
    let email = match args.username {
        Some(email) => email,
        None => {
            log::info!("Enter Apple ID email: ");
            read_line()?.unwrap_or_default()
        }
    };
    let password = match args.password {
        Some(password) => password,
        // Typed out of sight at a terminal; read as a plain line when piped in.
        None if io::stdin().is_terminal() => Password::new().with_prompt("Enter password").interact()?,
        None => {
            print!("Enter password: ");
            io::stdout().flush()?;
            read_line()?.unwrap_or_default()
        }
    };

    println!("Logging in...");
    let account = Account::login(|| Ok((email.clone(), password.clone())), ask_code, anisette).await?;
    saved_accounts().await?.accounts_add_from_session(email, account).await?;
    log::info!("Successfully logged in and account saved.");
    Ok(())
}

/// Asks for a two-factor code; "sms" instead has it sent by text, to a number picked when there are several.
fn ask_code(request: TwoFactorRequest) -> Result<TwoFactorAction, String> {
    let phones = &request.trusted_phone_numbers;
    if let Some(error) = &request.error {
        log::warn!("{error}");
    }
    let prompt = match request.method {
        TwoFactorMethod::Sms => "Enter the code sent via SMS: ",
        TwoFactorMethod::Device if !phones.is_empty() => {
            "Enter the code sent to your device, or type 'sms' to receive it by text message: "
        }
        TwoFactorMethod::Device => "Enter 2FA code: ",
    };
    log::info!("{prompt}");

    let code = read_line().map_err(|e| e.to_string())?;
    let code = code.ok_or_else(|| "no code entered".to_string())?;
    if phones.is_empty() || !code.eq_ignore_ascii_case("sms") {
        return Ok(TwoFactorAction::SubmitCode(code));
    }
    let picked = match phones.len() {
        1 => 0,
        _ => {
            let labels: Vec<_> = phones.iter().map(|p| format!("Phone ending in {}", p.last_two_digits)).collect();
            let select = Select::new().with_prompt("Send SMS to which number?").items(&labels).default(0);
            select.interact().map_err(|e| e.to_string())?
        }
    };
    Ok(TwoFactorAction::SendSms(phones[picked].id))
}

async fn logout() -> Result<()> {
    let mut accounts = saved_accounts().await?;
    let current = accounts.selected_account().ok_or_else(|| anyhow!("No account currently logged in"));
    let email = current?.email().clone();
    accounts.accounts_remove(&email).await?;
    log::info!("Successfully logged out and removed account.");
    Ok(())
}

async fn list() -> Result<()> {
    let accounts = saved_accounts().await?;
    if accounts.accounts().is_empty() {
        log::info!("No accounts found. Use 'account login' to add an account.");
        return Ok(());
    }
    let selected = accounts.selected_account().map(|a| a.email());
    log::info!("Saved accounts:");
    for (email, account) in accounts.accounts() {
        let mark = if selected == Some(email) { "(selected)" } else { "" };
        log::info!(" [{}] {email} {mark}", account.first_name());
    }
    Ok(())
}

async fn switch(email: &str) -> Result<()> {
    let mut accounts = saved_accounts().await?;
    if accounts.get_account(email).is_none() {
        return Err(anyhow!("Account '{email}' not found. Use 'account list' to see available accounts."));
    }
    accounts.account_select(email).await?;
    log::info!("Switched to account: {email}");
    Ok(())
}
