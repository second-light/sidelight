//! One way to a phone's services: usbmuxd (cable or Wi-Fi sync) or the RemotePairing tunnel.

use idevice::afc::AfcClient;
use idevice::installation_proxy::InstallationProxyClient;
use idevice::misagent::MisagentClient;
use idevice::provider::UsbmuxdProvider;
use idevice::{IdeviceService, RsdService};

use crate::Error;
use crate::remote::TunnelLink;

pub enum DeviceLink {
    Usbmuxd(UsbmuxdProvider),
    Tunnel(TunnelLink),
}

macro_rules! service {
    ($name:ident, $client:ty) => {
        pub async fn $name(&self) -> Result<$client, Error> {
            Ok(match self {
                DeviceLink::Usbmuxd(provider) => <$client>::connect(provider).await?,
                DeviceLink::Tunnel(tunnel) => {
                    let mut open = tunnel.0.lock().await;
                    let (handle, services) = &mut *open;
                    <$client>::connect_rsd(handle, services).await?
                }
            })
        }
    };
}

impl DeviceLink {
    service!(misagent, MisagentClient);
    service!(installation_proxy, InstallationProxyClient);
    service!(afc, AfcClient);
}
