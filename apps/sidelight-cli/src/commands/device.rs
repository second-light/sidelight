//! `sidelight-cli device`: puts an app or a pairing record on a phone, or an app on this Mac.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use clap::Args;
use dialoguer::Select;
use idevice::{IdeviceService, installation_proxy::InstallationProxyClient, usbmuxd::UsbmuxdAddr};
use sidelight_utils::{Device, Package, get_device_for_id};

#[derive(Args)]
#[command(arg_required_else_help = true)]
pub struct DeviceArgs {
    /// Device UDID to target (optional, will prompt if not provided)
    #[arg(short = 'u', long = "udid", value_name = "UDID")]
    udid: Option<String>,
    /// Install app at specified path to device (.ipa, .app)
    #[arg(short = 'i', long = "install", value_name = "PATH")]
    install: Option<PathBuf>,
    /// Install pairing record from specified path to device
    #[arg(short = 'p', long = "pairing", requires = "pairing_path")]
    #[cfg_attr(
        all(target_os = "macos", target_arch = "aarch64"),
        arg(conflicts_with = "mac")
    )]
    pairing: bool,
    /// Path to pairing record to install (i.e. /Documents/pairingFile.plist)
    #[arg(long = "pairing-path", value_name = "PATH", requires = "pairing")]
    pairing_path: Option<PathBuf>,
    /// App identifier for the app to use for pairing record installation (optional, will prompt if not provided)
    #[arg(long = "pairing-app-identifier", value_name = "IDENTIFIER")]
    pairing_app_identifier: Option<String>,
    #[command(flatten)]
    mac: ThisMac,
}

// `--mac`, for the commands that install: only Apple-silicon Macs run iPhone apps, so only there does it exist.
// (A `///` comment here would become the commands' help.)
#[derive(Args)]
pub struct ThisMac {
    /// Install to connected Mac (arm64 only)
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[arg(short = 'm', long = "mac", conflicts_with = "udid")]
    mac: bool,
}

impl ThisMac {
    pub fn chosen(&self) -> bool {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        return self.mac;
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        false
    }
}

pub async fn execute(args: DeviceArgs) -> Result<()> {
    if args.mac.chosen() {
        if let Some(path) = args.install {
            let (_package, app) = unpacked(path)?;
            log::info!("Installing app at {app:?} to connected Mac");
            sidelight_utils::install_app_mac(&app).await?;
        }
        return Ok(());
    }

    let device = pick_device(args.udid).await?;
    if let Some(path) = args.install {
        let (_package, app) = unpacked(path)?;
        log::info!("Installing app at {app:?} to device {}", device.name);
        device
            .install_app(&app, |progress| async move { log::info!("{progress}") })
            .await?;
    }
    if let (true, Some(record)) = (args.pairing, args.pairing_path) {
        log::info!(
            "Installing pairing record from {record:?} to device {}",
            device.name
        );
        let app = match args.pairing_app_identifier {
            Some(app) => app,
            None => pick_app(&device).await?,
        };
        let record = record
            .to_str()
            .ok_or_else(|| anyhow!("The pairing record's path isn't valid text"))?;
        device.install_pairing_record(&app, record).await?;
    }
    Ok(())
}

/// The app at `path`: a folder as it is, or an .ipa unpacked into a work folder that lasts as long as its `Package`.
fn unpacked(path: PathBuf) -> Result<(Option<Package>, PathBuf)> {
    if path.is_dir() {
        return Ok((None, path));
    }
    let package = Package::new(path)?;
    let app = package.get_package_bundle()?.bundle_dir().clone();
    Ok((Some(package), app))
}

/// The device Apple's device service knows by `number`, or else one picked from those connected.
pub async fn pick_device(number: Option<String>) -> Result<Device> {
    if let Some(number) = number {
        return Ok(get_device_for_id(&number).await?);
    }
    let mut usbmuxd = UsbmuxdAddr::from_env_var()
        .unwrap_or_default()
        .connect(0)
        .await?;
    let connected = usbmuxd.get_devices().await?;
    if connected.is_empty() {
        return Err(anyhow!(
            "No devices connected. Please connect a device or give its number with --udid"
        ));
    }
    let devices = futures::future::join_all(connected.into_iter().map(Device::new)).await;
    let names: Vec<_> = devices.iter().map(Device::to_string).collect();
    let select = Select::new().with_prompt("Select a device to register and install to");
    let picked = select.items(&names).default(0).interact()?;
    Ok(devices[picked].clone())
}

/// An app the user installed on `device`, picked by its bundle ID.
async fn pick_app(device: &Device) -> Result<String> {
    let usbmuxd = device
        .usbmuxd_device
        .as_ref()
        .ok_or_else(|| anyhow!("Device is not connected via USB"))?;
    let provider = usbmuxd.to_provider(
        UsbmuxdAddr::from_env_var().unwrap_or_default(),
        "App Installation",
    );
    let mut installer = InstallationProxyClient::connect(&provider)
        .await
        .map_err(|e| anyhow!("Failed to create installation proxy client: {e}"))?;
    let apps = installer.get_apps(Some("User"), None).await;
    let mut ids: Vec<_> = apps
        .map_err(|e| anyhow!("Failed to get installed apps: {e}"))?
        .into_keys()
        .collect();
    ids.sort();
    let picked = Select::new()
        .with_prompt("Select an installed app")
        .items(&ids)
        .default(0)
        .interact()?;
    Ok(ids.swap_remove(picked))
}
