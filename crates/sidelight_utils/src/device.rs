//! A phone or iPad: its name, the apps on it, and putting apps, profiles and pairing files onto it.

use crate::{Error, link::DeviceLink, options::SignerAppReal, remote::TunnelLink};
use idevice::{
    IdeviceService, RemoteXpcClient,
    afc::opcode::AfcFopenMode,
    core_device_proxy::CoreDeviceProxy,
    house_arrest::HouseArrestClient,
    installation_proxy::InstallationProxyClient,
    lockdown::LockdownClient,
    provider::UsbmuxdProvider,
    remote_pairing::{RemotePairingClient, RpPairingFile},
    rsd::RsdHandshake,
    tcp::handle::{AdapterHandle, StreamHandle},
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice},
    utils::installation,
};
use plist::{Dictionary, Value};
use sidelight_core::{MobileProvision, developer::Platform};
use std::{
    collections::HashMap,
    fmt,
    future::Future,
    path::{Component, Path, PathBuf},
    time::Duration,
};

// How this program names itself to the device's services.
const CONNECTION_LABEL: &str = "plume_info";
pub const INSTALLATION_LABEL: &str = "plume_install";
const HOUSE_ARREST_LABEL: &str = "plume_house_arrest";

const NOT_CONNECTED: &str = "Device is not connected";
const NOT_ON_USB: &str = "Device is not connected via USB";

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub udid: String,
    pub device_id: u32,
    /// How Apple's device service (usbmuxd) reaches it, by cable or Wi-Fi; `None` for this Mac itself.
    pub usbmuxd_device: Option<UsbmuxdDevice>,
    /// Set while a refresh reaches the phone through its RemotePairing tunnel; used before usbmuxd.
    pub tunnel: Option<TunnelLink>,
    /// This Mac, added by hand as a place to install (Apple silicon only).
    pub is_mac: bool,
    /// An iPad, by its `DeviceClass`.
    pub tablet: bool,
    /// An Apple TV, reached only through its RemotePairing tunnel (`apple_tv.rs`).
    pub apple_tv: bool,
}

fn usbmuxd() -> UsbmuxdAddr {
    UsbmuxdAddr::from_env_var().unwrap_or_default()
}

impl Device {
    pub async fn new(usbmuxd_device: UsbmuxdDevice) -> Self {
        let (name, tablet) = name_of(&usbmuxd_device, usbmuxd(), Duration::from_secs(10)).await;
        Self {
            name,
            udid: usbmuxd_device.udid.clone(),
            device_id: usbmuxd_device.device_id,
            usbmuxd_device: Some(usbmuxd_device),
            tunnel: None,
            is_mac: false,
            tablet,
            apple_tv: false,
        }
    }

    /// This Mac as a place to install (Apple silicon runs iPhone apps): no device service reaches it.
    pub fn this_mac(name: String, udid: String) -> Self {
        Self {
            name,
            udid,
            device_id: u32::MAX,
            usbmuxd_device: None,
            tunnel: None,
            is_mac: true,
            tablet: false,
            apple_tv: false,
        }
    }

    /// An Apple TV, with its tunnel once reached. Its number in lists comes from its UDID, above any the device
    /// service gives.
    pub fn apple_tv(name: String, udid: String, tunnel: Option<TunnelLink>) -> Self {
        let hash = udid.bytes().fold(2_166_136_261u32, |h, b| {
            (h ^ b as u32).wrapping_mul(16_777_619)
        });
        Self {
            name,
            udid,
            device_id: 0xF000_0000 | (hash % 0x0FFF_FFF0),
            usbmuxd_device: None,
            tunnel,
            is_mac: false,
            tablet: false,
            apple_tv: true,
        }
    }

    /// What Apple registers it as.
    pub fn platform(&self) -> Platform {
        match self.apple_tv {
            true => Platform::Tvos,
            false => Platform::Ios,
        }
    }

    /// The way to the phone's services: the tunnel if one is open, else usbmuxd.
    pub fn link(&self, label: &str) -> Result<DeviceLink, Error> {
        match (&self.tunnel, &self.usbmuxd_device) {
            (Some(tunnel), _) => Ok(DeviceLink::Tunnel(tunnel.clone())),
            (None, Some(device)) => Ok(DeviceLink::Usbmuxd(device.to_provider(usbmuxd(), label))),
            (None, None) => Err(Error::Other(NOT_CONNECTED.into())),
        }
    }

    /// The way through usbmuxd only, or `not_connected` as the error.
    fn usbmuxd_provider(&self, label: &str, not_connected: &str) -> Result<UsbmuxdProvider, Error> {
        let device = self
            .usbmuxd_device
            .as_ref()
            .ok_or_else(|| Error::Other(not_connected.into()))?;
        Ok(device.to_provider(usbmuxd(), label))
    }

    /// Every app installed by the user, by bundle ID, as the device describes it.
    async fn user_apps(&self) -> Result<HashMap<String, Value>, Error> {
        let provider = self.usbmuxd_provider(INSTALLATION_LABEL, NOT_ON_USB)?;
        let mut apps = InstallationProxyClient::connect(&provider).await?;
        Ok(apps.get_apps(Some("User"), None).await?)
    }

    /// Every app installed by the user, bundle ID to the name the device shows.
    pub async fn app_names(&self) -> Result<HashMap<String, String>, Error> {
        let apps = self.user_apps().await?;
        Ok(apps
            .into_iter()
            .filter_map(|(id, info)| Some((id, shown_name(&info)?)))
            .collect())
    }

    /// The installed apps that can take a pairing file.
    pub async fn installed_apps(&self) -> Result<Vec<SignerAppReal>, Error> {
        let apps = self.user_apps().await?.into_iter().map(|(id, info)| {
            SignerAppReal::from_bundle_identifier_and_name(Some(&id), shown_name(&info).as_deref())
        });
        Ok(apps
            .filter(|app| app.app.supports_pairing_file_alt())
            .collect())
    }

    /// What the device says about one installed app, if it is there.
    async fn installed_info(&self, bundle_id: &str) -> Result<Option<Dictionary>, Error> {
        let mut apps = self.link(INSTALLATION_LABEL)?.installation_proxy().await?;
        let mut found = apps
            .get_apps(Some("User"), Some(vec![bundle_id.to_owned()]))
            .await?;
        Ok(found.remove(bundle_id).and_then(Value::into_dictionary))
    }

    /// The build and version of `bundle_id` on the device, or None if it isn't installed.
    pub async fn installed_version(&self, bundle_id: &str) -> Result<Option<String>, Error> {
        Ok(self
            .installed_info(bundle_id)
            .await?
            .as_ref()
            .map(crate::update::version))
    }

    /// The team and keychain groups the copy of `bundle_id` on the device was signed with, if there is one.
    pub async fn installed_keychain(
        &self,
        bundle_id: &str,
    ) -> Result<Option<(Option<String>, Vec<String>)>, Error> {
        if self.link(INSTALLATION_LABEL).is_err() {
            return Ok(None);
        }
        let info = self.installed_info(bundle_id).await?;
        let Some(entitlements) = info
            .as_ref()
            .and_then(|i| i.get("Entitlements"))
            .and_then(Value::as_dictionary)
        else {
            return Ok(None);
        };
        let team = entitlements
            .get("com.apple.developer.team-identifier")
            .and_then(Value::as_string);
        let groups = entitlements
            .get("keychain-access-groups")
            .and_then(Value::as_array);
        let groups = groups
            .into_iter()
            .flatten()
            .filter_map(Value::as_string)
            .map(str::to_owned)
            .collect();
        Ok(Some((team.map(str::to_owned), groups)))
    }

    /// Installs a provisioning profile. Sent by hand rather than with `MisagentClient::install`, which drops a
    /// refusal's code (misagent answers with a negative status, read as "not an unsigned integer").
    pub async fn install_profile(&self, profile: &MobileProvision) -> Result<(), Error> {
        let mut misagent = self.link(INSTALLATION_LABEL)?.misagent().await?;
        let request = Dictionary::from_iter([
            ("MessageType".to_owned(), Value::from("Install")),
            ("Profile".to_owned(), Value::Data(profile.data.clone())),
            ("ProfileType".to_owned(), Value::from("Provisioning")),
        ]);
        let mut body = Vec::new();
        Value::Dictionary(request).to_writer_xml(&mut body)?;
        let message = [(body.len() as u32).to_be_bytes().as_slice(), &body].concat();
        misagent.idevice.send_raw(&message).await?;

        let length = misagent.idevice.read_raw(4).await?;
        let length = u32::from_be_bytes([length[0], length[1], length[2], length[3]]) as usize;
        if length > 1 << 20 {
            return Err(Error::Other(format!(
                "misagent answered with {length} bytes"
            )));
        }
        let reply = Value::from_reader(std::io::Cursor::new(
            misagent.idevice.read_raw(length).await?,
        ))?;
        match reply.as_dictionary().and_then(|d| d.get("Status")) {
            Some(Value::Integer(status)) if status.as_signed() == Some(0) => Ok(()),
            Some(Value::Integer(status)) => {
                let code = status.as_signed().unwrap_or(-1);
                let message = format!(
                    "the device refused the new profile (misagent {code}, 0x{:08x})",
                    code as u32
                );
                Err(Error::Other(message))
            }
            _ => Err(Error::Other(format!(
                "unexpected answer from misagent: {reply:?}"
            ))),
        }
    }

    /// Gives the app `identifier` this computer's pairing record, at `path` in its Documents, so it can reach
    /// the phone's services over Wi-Fi on its own (which this also switches on).
    pub async fn install_pairing_record(
        &self,
        identifier: &String,
        path: &str,
    ) -> Result<(), Error> {
        let provider = self.usbmuxd_provider(HOUSE_ARREST_LABEL, NOT_ON_USB)?;
        let mut pairing = usbmuxd()
            .connect(0)
            .await?
            .get_pair_record(&self.udid)
            .await?;

        let mut lockdown = LockdownClient::connect(&provider).await?;
        lockdown.start_session(&pairing).await.ok();
        let wifi = lockdown.set_value(
            "EnableWifiDebugging",
            true.into(),
            Some("com.apple.mobile.wireless_lockdown"),
        );
        wifi.await.ok();

        pairing.udid = Some(self.udid.clone());
        let bytes = pairing
            .serialize()
            .map_err(|e| Error::Other(e.to_string()))?;
        write_into_app(&provider, identifier, path, &bytes).await
    }

    /// Like `install_pairing_record`, with the phone's remote pairing (iOS 17 and later) made or read from
    /// `path_to_store`.
    pub async fn install_remote_pairing_record(
        &self,
        identifier: &String,
        path: &str,
        path_to_store: PathBuf,
    ) -> Result<(), Error> {
        let provider = self.usbmuxd_provider(HOUSE_ARREST_LABEL, NOT_ON_USB)?;
        let pairing = self.remote_pairing(&provider, path_to_store).await?;
        write_into_app(&provider, identifier, path, &pairing.to_bytes()).await
    }

    /// The phone's remote pairing (refresh from anywhere): `<dir>/plume_<udid>.plist`, made if there isn't one
    /// (the phone asks to Trust this computer), readable only by this user either way.
    pub async fn ensure_remote_pairing(&self, dir: PathBuf) -> Result<RpPairingFile, Error> {
        let provider = self.usbmuxd_provider(INSTALLATION_LABEL, NOT_CONNECTED)?;
        let pairing = self.remote_pairing(&provider, dir.clone()).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.join(format!("plume_{}.plist", self.udid));
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(pairing)
    }

    /// Reads the saved remote pairing, or pairs again through the phone's untrusted tunnel service and saves
    /// it. The service is reached twice: the first exchange sets up the pairing, the second confirms it.
    async fn remote_pairing(
        &self,
        provider: &UsbmuxdProvider,
        dir: PathBuf,
    ) -> Result<RpPairingFile, Error> {
        let saved = dir.join(format!("plume_{}.plist", self.udid));
        if saved.exists() {
            return Ok(RpPairingFile::read_from_file(saved).await?);
        }

        let proxy = CoreDeviceProxy::connect(provider).await?;
        let rsd_port = proxy.tunnel_info().server_rsd_port;
        let mut tunnel = proxy.create_software_tunnel()?;
        tunnel.set_mss(crate::remote::TUNNEL_MSS);
        let mut tunnel = tunnel.to_async_handle();
        let services = RsdHandshake::new(tunnel.connect(rsd_port).await?)
            .await?
            .services;
        let service = services
            .get("com.apple.internal.dt.coredevice.untrusted.tunnelservice")
            .ok_or_else(|| Error::Other("Tunnel service not found".into()))?;

        let id: String = uuid::Uuid::new_v4()
            .simple()
            .to_string()
            .chars()
            .take(6)
            .collect();
        let host = format!("plume-{id}");
        let mut pairing = RpPairingFile::generate(&host);
        // Both connections stay open until the pairing is saved: the service sees the first one still there.
        let mut first = RemotePairingClient::new(
            xpc_to(&mut tunnel, service.port).await?,
            &host,
            &mut pairing,
        );
        first.connect(async |_| "000000".to_owned(), ()).await?;
        let mut second = RemotePairingClient::new(
            xpc_to(&mut tunnel, service.port).await?,
            &host,
            &mut pairing,
        );
        second.connect(async |_| "000000".to_owned(), ()).await?;
        crate::write_private(&saved, &pairing.to_bytes())?;
        Ok(pairing)
    }

    /// The phone's model (`ProductType`, such as `iPad14,8`).
    pub async fn product_type(&self) -> Result<String, Error> {
        let provider = self.usbmuxd_provider(CONNECTION_LABEL, NOT_CONNECTED)?;
        let mut lockdown = LockdownClient::connect(&provider).await?;
        match lockdown.get_value(Some("ProductType"), None).await? {
            Value::String(model) => Ok(model),
            other => Err(Error::Other(format!("unexpected ProductType: {other:?}"))),
        }
    }

    /// Sends the whole app and installs it, reporting progress in percent.
    pub async fn install_app<F, Fut>(
        &self,
        app_path: &PathBuf,
        progress_callback: F,
    ) -> Result<(), Error>
    where
        F: FnMut(i32) -> Fut + Send + Clone + 'static,
        Fut: Future<Output = ()> + Send,
    {
        if let Some(tunnel) = &self.tunnel {
            let link = DeviceLink::Tunnel(tunnel.clone());
            return crate::update::install_whole(&link, app_path, progress_callback).await;
        }
        let provider = self.usbmuxd_provider(INSTALLATION_LABEL, NOT_ON_USB)?;
        let report = move |(percent, ()): (u64, ())| {
            let mut report = progress_callback.clone();
            async move { report(percent as i32).await }
        };
        installation::install_package_with_callback(&provider, app_path, None, report, ()).await?;
        Ok(())
    }

    /// Like `install_app`, but keeps a record of what was sent in `records`, and with `try_changes` sends only
    /// what changed since the last install recorded there. When what must go (the changes, or the whole app) is
    /// more than `max_send` bytes, nothing is sent: `NeedsFullInstall`.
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
        Fut: Future<Output = ()> + Send,
    {
        let link = self.link(INSTALLATION_LABEL)?;
        crate::update::install(
            &link,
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

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let how = match self.usbmuxd_device.as_ref().map(|d| &d.connection_type) {
            Some(Connection::Usb) => "USB",
            Some(Connection::Network(_)) => "WiFi",
            Some(Connection::Unknown(_)) => "Unknown",
            None if self.apple_tv => "Apple TV",
            None => "LOCAL",
        };
        write!(f, "[{how}] {}", self.name)
    }
}

/// The name an app shows under its icon.
/// A fresh connection to the tunnel service at `port`, past its opening handshake.
async fn xpc_to(
    tunnel: &mut AdapterHandle,
    port: u16,
) -> Result<RemoteXpcClient<StreamHandle>, Error> {
    let mut xpc = RemoteXpcClient::new(tunnel.connect(port).await?).await?;
    xpc.do_handshake().await?;
    let _ = xpc.recv_root().await;
    Ok(xpc)
}

fn shown_name(info: &Value) -> Option<String> {
    let info = info.as_dictionary()?;
    let name = ["CFBundleDisplayName", "CFBundleName", "CFBundleExecutable"]
        .iter()
        .find_map(|key| info.get(key)?.as_string())?;
    Some(name.to_owned())
}

/// Writes `bytes` to `path` in the Documents folder of the app `identifier`, making the folders above it.
async fn write_into_app(
    provider: &UsbmuxdProvider,
    identifier: &String,
    path: &str,
    bytes: &[u8],
) -> Result<(), Error> {
    let mut documents = HouseArrestClient::connect(provider)
        .await?
        .vend_documents(identifier.clone())
        .await?;
    for folder in folders_above(path) {
        documents.mk_dir(&folder).await?;
    }
    documents
        .open(path, AfcFopenMode::Wr)
        .await?
        .write_entire(bytes)
        .await?;
    Ok(())
}

/// Each folder `path` is in, outermost first, as the phone names them.
fn folders_above(path: &str) -> Vec<String> {
    let Some(parent) = Path::new(path).parent() else {
        return Vec::new();
    };
    let mut current = if parent.has_root() {
        "/".to_owned()
    } else {
        String::new()
    };
    let mut folders = Vec::new();
    for part in parent.components() {
        if let Component::Normal(name) = part {
            if !folders.is_empty() {
                current.push('/');
            }
            current.push_str(&name.to_string_lossy());
            folders.push(current.clone());
        }
    }
    folders
}

/// The phone's name and whether it's an iPad; no name after `limit`, so one phone can't hold up the list.
pub(crate) async fn name_of(
    device: &UsbmuxdDevice,
    addr: UsbmuxdAddr,
    limit: Duration,
) -> (String, bool) {
    let ask = async {
        let mut lockdown =
            LockdownClient::connect(&device.to_provider(addr, CONNECTION_LABEL)).await?;
        let values = lockdown.get_value(None, None).await?;
        let value = |key| values.as_dictionary()?.get(key)?.as_string();
        let name = value("DeviceName").unwrap_or_default().to_owned();
        Ok::<_, Error>((name, value("DeviceClass") == Some("iPad")))
    };
    match tokio::time::timeout(limit, ask).await {
        Ok(Ok(found)) => {
            crate::log_mask::hide(&found.0);
            found
        }
        _ => (String::new(), false),
    }
}

/// The device usbmuxd knows by this number.
pub async fn get_device_for_id(device_id: &str) -> Result<Device, Error> {
    let devices = usbmuxd().connect(0).await?.get_devices().await?;
    let found = devices
        .into_iter()
        .find(|d| d.device_id.to_string() == device_id);
    let found = found.ok_or_else(|| Error::Other(format!("Device ID {device_id} not found")))?;
    Ok(Device::new(found).await)
}

/// Installs an iPhone app on this Mac (Apple silicon) in `/Applications/iOS`, wrapped the way macOS runs
/// them: `<name>/Wrapper/<name>`, with `<name>/WrappedBundle` a link to it.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub async fn install_app_mac(app_path: &PathBuf) -> Result<(), Error> {
    use tokio::fs;
    let stage = crate::stage::Stage::new("mac_stage")?;
    let name = app_path
        .file_name()
        .ok_or_else(|| Error::Other("Invalid app path".into()))?;
    let wrapped = stage.path().join(name);
    let wrapper = wrapped.join("Wrapper");
    fs::create_dir_all(&wrapper).await?;
    crate::copy_dir_recursively(app_path, &wrapper.join(name)).await?;
    fs::symlink(
        Path::new("Wrapper").join(name),
        wrapped.join("WrappedBundle"),
    )
    .await?;

    let installed = Path::new("/Applications/iOS").join(name);
    fs::create_dir_all("/Applications/iOS").await?;
    fs::remove_dir_all(&installed).await.ok();
    let failed = |_| Error::BundleFailedToCopy(installed.to_string_lossy().into_owned());
    fs::rename(&wrapped, &installed).await.map_err(failed)?;
    Ok(())
}

/// Elsewhere, there is nothing to install on.
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub async fn install_app_mac(_app_path: &PathBuf) -> Result<(), Error> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::folders_above;

    #[test]
    fn folders_made_for_a_pairing_file() {
        let cases: [(&str, &[&str]); 10] = [
            ("/Documents/pairingFile.plist", &["/Documents"]),
            (
                "/Documents/SideStore/Documents/ALTPairingFile.mobiledevicepairing",
                &[
                    "/Documents",
                    "/Documents/SideStore",
                    "/Documents/SideStore/Documents",
                ],
            ),
            (
                "/Documents/pairing file/pairingFile.plist",
                &["/Documents", "/Documents/pairing file"],
            ),
            ("/Documents/rpPairingFile.plist", &["/Documents"]),
            ("file.plist", &[]),
            ("a/b/c.txt", &["a", "a/b"]),
            ("/x.plist", &[]),
            ("./a/../b/c", &["a", "a/b"]),
            ("", &[]),
            ("/", &[]),
        ];
        for (path, want) in cases {
            assert_eq!(folders_above(path), want, "{path:?}");
        }
        #[cfg(unix)] // Windows reads a leading "//" as a network share.
        assert_eq!(folders_above("//a//b/c"), ["/a", "/a/b"]);
    }
}
