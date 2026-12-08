use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use idevice::core_device_proxy::CoreDeviceProxy;
use idevice::installation_proxy::InstallationProxyClient;
use idevice::lockdown::LockdownClient;
use idevice::provider::UsbmuxdProvider;
use idevice::remote_pairing::{RemotePairingClient, RpPairingFile};
use idevice::rsd::RsdHandshake;
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice};
use idevice::utils::installation;
use idevice::{IdeviceService, RemoteXpcClient};
use plume_core::MobileProvision;

use crate::Error;
use crate::link::DeviceLink;
use crate::remote::TunnelLink;
use crate::options::SignerAppReal;
use idevice::afc::opcode::AfcFopenMode;
use idevice::house_arrest::HouseArrestClient;
use plist::Value;

pub const CONNECTION_LABEL: &str = "plume_info";
pub const INSTALLATION_LABEL: &str = "plume_install";
pub const HOUSE_ARREST_LABEL: &str = "plume_house_arrest";

macro_rules! get_dict_string {
    ($dict:expr, $key:expr) => {
        $dict
            .as_dictionary()
            .and_then(|dict| dict.get($key))
            .and_then(|v| v.as_string())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "".to_string())
    };
}

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub udid: String,
    pub device_id: u32,
    pub usbmuxd_device: Option<UsbmuxdDevice>,
    /// Set while a refresh reaches the phone through its RemotePairing tunnel; used before usbmuxd.
    pub tunnel: Option<TunnelLink>,
    // On x86_64 macs, `is_mac` variable should never be true
    // since its only true if the device is added manually.
    pub is_mac: bool,
    /// An iPad, by its `DeviceClass`.
    pub tablet: bool,
}

impl Device {
    /// The way to the phone's services: the tunnel if one is open, else usbmuxd.
    pub fn link(&self, label: &str) -> Result<DeviceLink, Error> {
        if let Some(tunnel) = &self.tunnel {
            return Ok(DeviceLink::Tunnel(tunnel.clone()));
        }
        match &self.usbmuxd_device {
            Some(device) => Ok(DeviceLink::Usbmuxd(
                device.to_provider(UsbmuxdAddr::from_env_var().unwrap_or_default(), label),
            )),
            None => Err(Error::Other("Device is not connected".to_string())),
        }
    }

    pub async fn new(usbmuxd_device: UsbmuxdDevice) -> Self {
        let (name, tablet) = name_of(
            &usbmuxd_device,
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            std::time::Duration::from_secs(10),
        )
        .await;

        Device {
            name,
            udid: usbmuxd_device.udid.clone(),
            device_id: usbmuxd_device.device_id.clone(),
            usbmuxd_device: Some(usbmuxd_device),
            tunnel: None,
            is_mac: false,
            tablet,
        }
    }

    /// Every app installed by the user, by bundle ID, as the device describes it.
    async fn user_apps(&self) -> Result<HashMap<String, Value>, Error> {
        let device = self
            .usbmuxd_device
            .as_ref()
            .ok_or_else(|| Error::Other("Device is not connected via USB".to_string()))?;
        let provider = device.to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            INSTALLATION_LABEL,
        );
        let mut ic = InstallationProxyClient::connect(&provider).await?;
        Ok(ic.get_apps(Some("User"), None).await?)
    }

    /// Every app installed by the user, bundle ID to the name the device shows.
    pub async fn app_names(&self) -> Result<HashMap<String, String>, Error> {
        Ok(self
            .user_apps()
            .await?
            .into_iter()
            .filter_map(|(id, info)| Some((id, get_app_name_from_info(&info)?)))
            .collect())
    }

    pub async fn installed_apps(&self) -> Result<Vec<SignerAppReal>, Error> {
        let apps = self.user_apps().await?;

        let mut found_apps = Vec::new();

        for (bundle_id, info) in apps {
            let app_name = get_app_name_from_info(&info);
            let signer_app = SignerAppReal::from_bundle_identifier_and_name(
                Some(bundle_id.as_str()),
                app_name.as_deref(),
            );

            if signer_app.app.supports_pairing_file_alt()
                && !found_apps
                    .iter()
                    .any(|a: &SignerAppReal| a.bundle_id == signer_app.bundle_id)
            {
                found_apps.push(signer_app);
            }
        }

        Ok(found_apps)
    }

    /// The build and version of `bundle_id` on the device, or None if it isn't installed.
    pub async fn installed_version(&self, bundle_id: &str) -> Result<Option<String>, Error> {
        let mut ic = self.link(INSTALLATION_LABEL)?.installation_proxy().await?;
        let apps = ic
            .get_apps(Some("User"), Some(vec![bundle_id.to_string()]))
            .await?;
        Ok(apps
            .get(bundle_id)
            .and_then(Value::as_dictionary)
            .map(crate::update::version))
    }

    pub async fn is_app_installed(&self, bundle_id: &str) -> Result<bool, Error> {
        let mut ic = self.link(INSTALLATION_LABEL)?.installation_proxy().await?;
        let apps = ic.get_apps(Some("User"), None).await?;

        Ok(apps.contains_key(bundle_id))
    }

    /// The team and keychain groups the copy of `bundle_id` on the device was signed with, if
    /// there is one.
    pub async fn installed_keychain(
        &self,
        bundle_id: &str,
    ) -> Result<Option<(Option<String>, Vec<String>)>, Error> {
        let Ok(link) = self.link(INSTALLATION_LABEL) else {
            return Ok(None);
        };
        let mut ic = link.installation_proxy().await?;
        let apps = ic.get_apps(Some("User"), Some(vec![bundle_id.to_string()])).await?;
        let Some(ents) = apps
            .get(bundle_id)
            .and_then(Value::as_dictionary)
            .and_then(|d| d.get("Entitlements"))
            .and_then(Value::as_dictionary)
        else {
            return Ok(None);
        };
        let team = ents
            .get("com.apple.developer.team-identifier")
            .and_then(Value::as_string)
            .map(str::to_owned);
        let groups = ents
            .get("keychain-access-groups")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_string).map(str::to_owned).collect())
            .unwrap_or_default();
        Ok(Some((team, groups)))
    }

    pub async fn install_profile(&self, profile: &MobileProvision) -> Result<(), Error> {
        let link = self.link(INSTALLATION_LABEL)?;

        // Sent by hand rather than with `MisagentClient::install`, which drops a refusal's code
        // (misagent answers with a negative status, read as "not an unsigned integer").
        let mut mc = link.misagent().await?;
        let mut request = plist::Dictionary::new();
        request.insert("MessageType".into(), "Install".into());
        request.insert("Profile".into(), Value::Data(profile.data.clone()));
        request.insert("ProfileType".into(), "Provisioning".into());
        let mut body = Vec::new();
        Value::Dictionary(request).to_writer_xml(&mut body)?;
        mc.idevice
            .send_raw(&[&(body.len() as u32).to_be_bytes()[..], &body].concat())
            .await?;
        let len = mc.idevice.read_raw(4).await?;
        let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
        if len > 1 << 20 {
            return Err(Error::Other(format!("misagent answered with {len} bytes")));
        }
        let reply = Value::from_reader(std::io::Cursor::new(mc.idevice.read_raw(len).await?))?;
        match reply.as_dictionary().and_then(|d| d.get("Status")) {
            Some(Value::Integer(status)) if status.as_signed() == Some(0) => Ok(()),
            Some(Value::Integer(status)) => {
                let code = status.as_signed().unwrap_or(-1);
                Err(Error::Other(format!(
                    "the device refused the new profile (misagent {code}, 0x{:08x})",
                    code as u32
                )))
            }
            _ => Err(Error::Other(format!(
                "unexpected answer from misagent: {reply:?}"
            ))),
        }
    }

    pub async fn pair(&self) -> Result<(), Error> {
        if self.usbmuxd_device.is_none() {
            return Err(Error::Other("Device is not connected via USB".to_string()));
        }

        let mut usbmuxd = UsbmuxdAddr::from_env_var()
            .unwrap_or_default()
            .connect(0)
            .await?;

        let provider = self.usbmuxd_device.clone().unwrap().to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            INSTALLATION_LABEL,
        );

        let mut lc = LockdownClient::connect(&provider).await?;
        let id = uuid::Uuid::new_v4().to_string().to_uppercase();
        let buid = usbmuxd.get_buid().await?;
        let mut pairing_file = lc.pair(id, buid, None).await?;
        pairing_file.udid = Some(self.udid.clone());
        let pairing_file = pairing_file.serialize()?;

        usbmuxd.save_pair_record(&self.udid, pairing_file).await?;

        Ok(())
    }

    pub async fn install_pairing_record(
        &self,
        identifier: &String,
        path: &str,
    ) -> Result<(), Error> {
        if self.usbmuxd_device.is_none() {
            return Err(Error::Other("Device is not connected via USB".to_string()));
        }

        let mut usbmuxd = UsbmuxdAddr::from_env_var()
            .unwrap_or_default()
            .connect(0)
            .await?;
        let provider = self.usbmuxd_device.clone().unwrap().to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            HOUSE_ARREST_LABEL,
        );
        let mut pairing_file = usbmuxd.get_pair_record(&self.udid).await?;

        // saving pairing record requires enabling wifi debugging
        // since operations are done over wifi
        let mut lc = LockdownClient::connect(&provider).await?;
        lc.start_session(&pairing_file).await.ok();
        lc.set_value(
            "EnableWifiDebugging",
            true.into(),
            Some("com.apple.mobile.wireless_lockdown"),
        )
        .await
        .ok();

        pairing_file.udid = Some(self.udid.clone());

        let hc = HouseArrestClient::connect(&provider).await?;
        let mut ac = hc.vend_documents(identifier.clone()).await?;
        if let Some(parent) = Path::new(path).parent() {
            let mut current = String::new();
            let has_root = parent.has_root();

            for component in parent.components() {
                if let Component::Normal(dir) = component {
                    if has_root && current.is_empty() {
                        current.push('/');
                    } else if !current.is_empty() && !current.ends_with('/') {
                        current.push('/');
                    }

                    current.push_str(&dir.to_string_lossy());
                    ac.mk_dir(&current).await?;
                }
            }
        }

        let mut f = ac.open(path, AfcFopenMode::Wr).await?;
        f.write_entire(&pairing_file.serialize().unwrap()).await?;

        Ok(())
    }

    pub async fn install_remote_pairing_record(
        &self,
        identifier: &String,
        path: &str,
        path_to_store: PathBuf,
    ) -> Result<(), Error> {
        if self.usbmuxd_device.is_none() {
            return Err(Error::Other("Device is not connected via USB".to_string()));
        }

        let provider = self.usbmuxd_device.clone().unwrap().to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            HOUSE_ARREST_LABEL,
        );

        let pairing_file = self.get_rsd_pairing_file(&provider, path_to_store).await?;

        let hc = HouseArrestClient::connect(&provider).await?;
        let mut ac = hc.vend_documents(identifier.clone()).await?;
        if let Some(parent) = Path::new(path).parent() {
            let mut current = String::new();
            let has_root = parent.has_root();

            for component in parent.components() {
                if let Component::Normal(dir) = component {
                    if has_root && current.is_empty() {
                        current.push('/');
                    } else if !current.is_empty() && !current.ends_with('/') {
                        current.push('/');
                    }

                    current.push_str(&dir.to_string_lossy());
                    ac.mk_dir(&current).await?;
                }
            }
        }

        let mut f = ac.open(path, AfcFopenMode::Wr).await?;
        f.write_entire(&pairing_file.to_bytes()).await?;

        Ok(())
    }

    async fn get_rsd_pairing_file(
        &self,
        provider: &UsbmuxdProvider,
        path: PathBuf,
    ) -> Result<RpPairingFile, Error> {
        let pairing_file_path = path.join(format!("plume_{}.plist", self.udid));

        if pairing_file_path.exists() {
            return Ok(RpPairingFile::read_from_file(pairing_file_path).await?);
        } else {
            let cdp = CoreDeviceProxy::connect(provider).await?;
            let cdp_port = cdp.tunnel_info().server_rsd_port;
            let mut cdp_adapter = cdp.create_software_tunnel()?;
            cdp_adapter.set_mss(crate::remote::TUNNEL_MSS);
            let mut cdp_adapter = cdp_adapter.to_async_handle();

            let cdp_stream = cdp_adapter.connect(cdp_port).await?;
            let cdp_handshake = RsdHandshake::new(cdp_stream).await?;

            let tunnel_service = cdp_handshake
                .services
                .get("com.apple.internal.dt.coredevice.untrusted.tunnelservice")
                .ok_or_else(|| Error::Other("Tunnel service not found".to_string()))?;

            let tunnel_service_stream = cdp_adapter.connect(tunnel_service.port).await?;
            let mut remote_xpc = RemoteXpcClient::new(tunnel_service_stream).await?;
            remote_xpc.do_handshake().await?;
            let _ = remote_xpc.recv_root().await;

            let suffix: String = uuid::Uuid::new_v4()
                .simple()
                .to_string()
                .chars()
                .take(6)
                .collect();

            let hostname = format!("plume-{}", suffix);

            let mut pairing_file = RpPairingFile::generate(&hostname);
            let mut pairing_client =
                RemotePairingClient::new(remote_xpc, &hostname, &mut pairing_file);
            pairing_client
                .connect(async |_| "000000".to_string(), ())
                .await?;

            let tunnel_service_stream = cdp_adapter.connect(tunnel_service.port).await?;
            let mut remote_xpc = RemoteXpcClient::new(tunnel_service_stream).await?;
            remote_xpc.do_handshake().await?;
            let _ = remote_xpc.recv_root().await;
            let mut pairing_client =
                RemotePairingClient::new(remote_xpc, &hostname, &mut pairing_file);
            pairing_client
                .connect(async |_| "000000".to_string(), ())
                .await?;

            let pairing_file_bytes = pairing_file.to_bytes();

            crate::write_private(&pairing_file_path, &pairing_file_bytes)?;

            Ok(pairing_file)
        }
    }

    /// The phone's remote pairing (refresh from anywhere): `<dir>/plume_<udid>.plist`, made if there
    /// isn't one (the phone asks to Trust this computer), readable only by this user either way.
    pub async fn ensure_remote_pairing(&self, dir: PathBuf) -> Result<RpPairingFile, Error> {
        let Some(device) = &self.usbmuxd_device else {
            return Err(Error::Other("Device is not connected".to_string()));
        };
        let provider = device.to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            INSTALLATION_LABEL,
        );
        let file = self.get_rsd_pairing_file(&provider, dir.clone()).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(format!("plume_{}.plist", self.udid));
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(file)
    }

    /// The phone's model (`ProductType`, such as `iPad14,8`).
    pub async fn product_type(&self) -> Result<String, Error> {
        let mut lockdown = self.link_lockdown().await?;
        match lockdown.get_value(Some("ProductType"), None).await? {
            Value::String(s) => Ok(s),
            other => Err(Error::Other(format!("unexpected ProductType: {other:?}"))),
        }
    }

    async fn link_lockdown(&self) -> Result<LockdownClient, Error> {
        let Some(device) = &self.usbmuxd_device else {
            return Err(Error::Other("Device is not connected".to_string()));
        };
        Ok(LockdownClient::connect(&device.to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            CONNECTION_LABEL,
        ))
        .await?)
    }

    pub async fn install_app<F, Fut>(
        &self,
        app_path: &PathBuf,
        progress_callback: F,
    ) -> Result<(), Error>
    where
        F: FnMut(i32) -> Fut + Send + Clone + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        if self.usbmuxd_device.is_none() {
            return Err(Error::Other("Device is not connected via USB".to_string()));
        }

        let provider = self.usbmuxd_device.clone().unwrap().to_provider(
            UsbmuxdAddr::from_env_var().unwrap_or_default(),
            INSTALLATION_LABEL,
        );

        let callback = move |(progress, _): (u64, ())| {
            let mut cb = progress_callback.clone();
            async move {
                cb(progress as i32).await;
            }
        };

        let state = ();

        installation::install_package_with_callback(&provider, app_path, None, callback, state)
            .await?;

        Ok(())
    }

    /// Like `install_app`, but keeps a record of what was sent in `records`, and with
    /// `try_changes` sends only what changed since the last install recorded there. When what must
    /// go (the changes, or the whole app) is more than `max_send` bytes, nothing is sent:
    /// `NeedsFullInstall`.
    pub async fn install_app_update<F, Fut>(
        &self,
        app_path: &PathBuf,
        records: &Path,
        try_changes: bool,
        max_send: Option<u64>,
        progress_callback: F,
    ) -> Result<(), Error>
    where
        F: FnMut(i32) -> Fut + Send + Clone + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        crate::update::install(
            &self.link(INSTALLATION_LABEL)?,
            &self.udid,
            app_path,
            records,
            try_changes,
            max_send,
            progress_callback,
        )
        .await
    }
}

fn get_app_name_from_info(info: &Value) -> Option<String> {
    let dict = info.as_dictionary()?;
    dict.get("CFBundleDisplayName")
        .and_then(|value| value.as_string())
        .or_else(|| dict.get("CFBundleName").and_then(|value| value.as_string()))
        .or_else(|| {
            dict.get("CFBundleExecutable")
                .and_then(|value| value.as_string())
        })
        .map(|value| value.to_string())
}

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {}",
            match &self.usbmuxd_device {
                Some(device) => match &device.connection_type {
                    Connection::Usb => "USB",
                    Connection::Network(_) => "WiFi",
                    Connection::Unknown(_) => "Unknown",
                },
                None => "LOCAL",
            },
            self.name
        )
    }
}

/// The phone's name and whether it's an iPad; no name after `limit`, so one phone can't hold up the list.
pub(crate) async fn name_of(
    device: &UsbmuxdDevice,
    addr: UsbmuxdAddr,
    limit: std::time::Duration,
) -> (String, bool) {
    let ask = async {
        let mut lockdown =
            LockdownClient::connect(&device.to_provider(addr, CONNECTION_LABEL)).await?;
        let values = lockdown.get_value(None, None).await?;
        Ok::<_, Error>((
            get_dict_string!(values, "DeviceName"),
            get_dict_string!(values, "DeviceClass") == "iPad",
        ))
    };
    match tokio::time::timeout(limit, ask).await {
        Ok(Ok(found)) => {
            crate::log_mask::hide(&found.0);
            found
        }
        _ => (String::new(), false),
    }
}

pub async fn get_device_for_id(device_id: &str) -> Result<Device, Error> {
    let mut usbmuxd = UsbmuxdAddr::from_env_var()
        .unwrap_or_default()
        .connect(0)
        .await?;
    let usbmuxd_device = usbmuxd
        .get_devices()
        .await?
        .into_iter()
        .find(|d| d.device_id.to_string() == device_id)
        .ok_or_else(|| Error::Other(format!("Device ID {device_id} not found")))?;

    Ok(Device::new(usbmuxd_device).await)
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub async fn install_app_mac(app_path: &PathBuf) -> Result<(), Error> {
    use crate::{copy_dir_recursively, stage::Stage};
    use tokio::fs;

    let stage = Stage::new("mac_stage")?;
    let app_name = app_path
        .file_name()
        .ok_or(Error::Other("Invalid app path".to_string()))?;

    // iOS Apps on macOS need to be wrapped in a special structure, more specifically
    // ```
    // LiveContainer.app
    // ├── WrappedBundle -> Wrapper/LiveContainer.app
    // └── Wrapper
    //     └── LiveContainer.app
    // ```
    // Then install to /Applications/...

    let outer_app_dir = stage.path().join(app_name);
    let wrapper_dir = outer_app_dir.join("Wrapper");

    fs::create_dir_all(&wrapper_dir).await?;

    copy_dir_recursively(app_path, &wrapper_dir.join(app_name)).await?;

    let wrapped_bundle_path = outer_app_dir.join("WrappedBundle");
    fs::symlink(
        PathBuf::from("Wrapper").join(app_name),
        &wrapped_bundle_path,
    )
    .await?;

    let applications_dir = PathBuf::from("/Applications/iOS");
    fs::create_dir_all(&applications_dir).await?;

    let applications_dir = applications_dir.join(app_name);

    fs::remove_dir_all(&applications_dir).await.ok();

    fs::rename(&outer_app_dir, &applications_dir)
        .await
        .map_err(|_| Error::BundleFailedToCopy(applications_dir.to_string_lossy().into_owned()))?;

    Ok(())
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub async fn install_app_mac(_app_path: &PathBuf) -> Result<(), Error> {
    Ok(())
}
