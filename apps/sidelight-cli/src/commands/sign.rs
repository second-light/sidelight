//! `sidelight-cli sign`: signs an app (a .app folder in place, or an .ipa) ad hoc, with PEM files or through the saved
//! Apple ID, and can install it on a device or this Mac.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use clap::Args;
use sidelight_core::{CertificateIdentity, MobileProvision};
use sidelight_utils::{Bundle, Device, Package, Signer, SignerMode, SignerOptions};

use super::device::{ThisMac, pick_device};
use super::{data_folder, pick_team, signed_in};

#[derive(Args)]
#[command(arg_required_else_help = true)]
pub struct SignArgs {
    /// Path to the app bundle or package to sign (.app or .ipa)
    #[arg(long, short, value_name = "PACKAGE")]
    package: PathBuf,
    /// PEM files for certificate and private key
    #[arg(long = "pem", value_name = "PEM", num_args = 1..)]
    pem_files: Option<Vec<PathBuf>>,
    /// Use Apple ID credentials for signing
    #[arg(long = "apple-id")]
    pub(crate) apple_id: bool,
    /// Provisioning profile files to embed
    #[arg(long = "provision", value_name = "PROVISION")]
    provisioning_files: Option<PathBuf>,
    /// Custom bundle identifier to set
    #[arg(long = "custom-identifier", value_name = "BUNDLE_ID")]
    bundle_identifier: Option<String>,
    /// Custom bundle name to set
    #[arg(long = "custom-name", value_name = "NAME")]
    name: Option<String>,
    /// Custom bundle version to set
    #[arg(long = "custom-version", value_name = "VERSION")]
    version: Option<String>,
    /// Perform ad-hoc signing (no certificate required)
    #[arg(long, short, num_args = 1..)]
    tweaks: Option<Vec<PathBuf>>,
    /// Register device and install after signing
    #[arg(long)]
    register_and_install: bool,
    /// Send only what changed since the last install to this device
    #[arg(long, requires = "register_and_install")]
    update: bool,
    /// Device UDID to register and install to (will prompt if not provided)
    #[arg(long, value_name = "UDID")]
    udid: Option<String>,
    /// Output path for signed .ipa (only for .ipa input)
    #[arg(long, short, value_name = "OUTPUT")]
    output: Option<PathBuf>,
    #[command(flatten)]
    mac: ThisMac,
}

pub async fn execute(args: SignArgs) -> Result<()> {
    let in_place = args.package.is_dir();
    if !in_place && !args.apple_id && args.output.is_none() {
        return Err(anyhow!(
            "-o/--output is required when signing an .ipa without --apple-id (ad-hoc mode)."
        ));
    }

    // An .ipa is unpacked into a work folder that lasts as long as `package`.
    let (bundle, package) = if in_place {
        log::warn!("⚠️  Signing bundle in place: {}", args.package.display());
        if args.output.is_some() {
            log::warn!(
                "Note: -o/--output flag is ignored for .app bundles (in-place signing only)"
            );
        }
        (Bundle::new(&args.package)?, None)
    } else {
        let package = Package::new(args.package.clone())?;
        (package.get_package_bundle()?, Some(package))
    };

    // PEM files come first; the Apple ID gives a team, its development certificate and its registrations.
    let apple = match (&args.pem_files, args.apple_id) {
        (None, true) => {
            let session = signed_in().await?;
            let team = pick_team(&session).await?;
            Some((session, team))
        }
        _ => None,
    };
    let identity = match (&args.pem_files, &apple) {
        (Some(files), _) => Some(CertificateIdentity::new_with_paths(Some(files.clone())).await?),
        (None, Some((session, team))) => Some(
            CertificateIdentity::new_with_session(session, data_folder(), None, team, false, None)
                .await?,
        ),
        (None, None) => None,
    };
    let options = SignerOptions {
        custom_identifier: args.bundle_identifier,
        custom_name: args.name,
        custom_version: args.version,
        tweaks: args.tweaks,
        mode: if identity.is_some() {
            SignerMode::Pem
        } else {
            SignerMode::Adhoc
        },
        ..Default::default()
    };
    let mut signer = Signer::new(identity, options);
    if let Some(path) = &args.provisioning_files {
        signer
            .provisioning_files
            .push(MobileProvision::load_with_path(path)?);
    }

    let on_mac = args.mac.chosen();
    let device = match (args.register_and_install, on_mac) {
        (false, _) => None,
        (true, true) => Some(this_mac()?),
        (true, false) => Some(pick_device(args.udid).await?),
    };

    match &apple {
        Some((session, team)) => {
            signer.modify_bundle(&bundle, &Some(team.clone())).await?;
            if let Some(device) = &device {
                log::info!("Registering device: {} ({})", device.name, device.udid);
                session
                    .qh_ensure_device(team, &device.name, &device.udid, device.platform())
                    .await?;
                if let Some(other) = signer.keep_installed_keychain(&bundle, device, team).await {
                    log::warn!(
                        "This app is on the device from another Apple ID (team {other}): it won't read what it kept in the keychain (some games then start a new game)"
                    );
                }
            }
            signer
                .register_bundle(&bundle, session, team, false)
                .await?;
        }
        None => signer.modify_bundle(&bundle, &None).await?,
    }
    signer.sign_bundle(&bundle).await?;

    if let Some(device) = &device {
        log::info!("Installing to device: {}", device.name);
        install(device, bundle.bundle_dir(), on_mac, args.update).await?;
        log::info!("Installation complete!");
    }

    if let Some(package) = package {
        match &args.output {
            Some(output) => {
                let signed = package.get_archive_based_on_path(bundle.bundle_dir())?;
                tokio::fs::copy(&signed, output).await?;
                log::info!("Saved signed package to: {}", output.display());
            }
            None => log::info!("Signed .ipa successfully (not archived, use -o to save)"),
        }
    }
    Ok(())
}

/// This Mac, as Apple's device list knows it (by its UDID).
fn this_mac() -> Result<Device> {
    #[cfg(target_os = "macos")]
    let udid = sidelight_gestalt::get_udid();
    #[cfg(not(target_os = "macos"))]
    let udid = None::<String>;
    let udid = udid.filter(|udid| !udid.trim().is_empty());
    let udid = udid.ok_or_else(|| anyhow!("Could not determine this Mac's UDID"))?;
    Ok(Device::this_mac("My Mac".into(), udid))
}

/// Installs the signed app: on this Mac, or on the device whole or (`update`) only what changed since the last time.
async fn install(device: &Device, app: &PathBuf, on_mac: bool, update: bool) -> Result<()> {
    let progress = |percent| async move { log::info!("Installation progress: {percent}%") };
    if on_mac {
        sidelight_utils::install_app_mac(app).await?;
    } else if update {
        device
            .install_app_update(app, &data_folder().join("updates"), true, None, progress)
            .await?;
    } else {
        device.install_app(app, progress).await?;
    }
    Ok(())
}
