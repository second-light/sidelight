//! Apple TVs. An Apple TV has no port and never joins Apple's device service (usbmuxd), so Sidelight pairs with one
//! itself, by the code the TV shows on its Remote App and Devices page, finds it on the home network by Bonjour, and
//! reaches its services through the RemotePairing tunnel, as Xcode does (docs/apple-tv.md).

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use idevice::ReadWrite;
use idevice::remote_pairing::{PeerDevice, RemotePairingClient, RpPairingFile, RpPairingSocket};
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent};
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::time::{Instant, timeout, timeout_at};

use crate::remote::{TunnelLink, open_tunnel};
use crate::{Device, Error};

/// What a TV on its pairing page offers on the network.
const PAIRING_PAGE: &str = "_remotepairing-manual-pairing._tcp.local.";
/// What a TV offers to the computers paired with it (iPhones and iPads offer it too).
const PAIRED: &str = "_remotepairing._tcp.local.";
/// The TVs paired with this computer, in the data folder. Each one's pairing is beside it as `plume_<udid>.plist`,
/// named as a phone's is.
const LIST: &str = "apple-tvs.json";
/// The name Sidelight pairs under.
const HOST: &str = "Sidelight";

/// How long a search of the network waits for answers.
pub const SEARCH: Duration = Duration::from_secs(4);

/// A TV showing its pairing page.
#[derive(Clone, Debug)]
pub struct Waiting {
    pub name: String,
    pub model: String,
    pub address: SocketAddr,
}

/// A TV paired with this computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairedTv {
    pub udid: String,
    pub name: String,
    pub model: String,
}

impl PairedTv {
    /// The TV as a place to install, not yet reached (`reach` opens its tunnel).
    pub fn device(&self) -> Device {
        Device::apple_tv(self.name.clone(), self.udid.clone(), None)
    }
}

fn pairing_path(dir: &Path, udid: &str) -> PathBuf {
    dir.join(format!("plume_{udid}.plist"))
}

/// The TVs this computer has paired with, from `dir`.
pub fn paired(dir: &Path) -> Vec<PairedTv> {
    std::fs::read(dir.join(LIST))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_paired(dir: &Path, list: &[PairedTv]) -> Result<(), Error> {
    let json = serde_json::to_vec_pretty(list).map_err(|e| Error::Other(e.to_string()))?;
    crate::write_private(&dir.join(LIST), &json)
}

/// Forgets the TV: off the list, its pairing moved to `bin` (the TV keeps listing Sidelight until it's removed
/// there too, in Remote App and Devices).
pub fn forget(
    dir: &Path,
    udid: &str,
    bin: impl Fn(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut list = paired(dir);
    list.retain(|tv| tv.udid != udid);
    save_paired(dir, &list)?;
    let pairing = pairing_path(dir, udid);
    if pairing.exists() {
        bin(&pairing)?;
    }
    Ok(())
}

/// Every TV showing its pairing page, as found within `wait`.
pub async fn waiting(wait: Duration) -> Result<Vec<Waiting>, Error> {
    let found = browse(PAIRING_PAGE, wait, |_| false).await?;
    Ok(found
        .iter()
        .filter_map(|service| {
            Some(Waiting {
                name: text(service, "name").unwrap_or_else(|| instance_name(service)),
                model: text(service, "model").unwrap_or_default(),
                address: address_of(service)?,
            })
        })
        .collect())
}

/// Pairs with `tv`, which then shows a code: `code` is asked for it. The pairing is saved in `dir` and the TV added
/// to the list; it's then reached once through its paired door (which also gives its UDID), and comes back ready
/// to use.
pub async fn pair<F, Fut>(tv: &Waiting, dir: &Path, code: F) -> Result<Device, Error>
where
    F: Fn() -> Fut,
    Fut: Future<Output = String>,
{
    let unique = uuid::Uuid::new_v4().simple().to_string();
    let mut pairing = RpPairingFile::generate(&format!("sidelight-{unique}"));
    let stream = timeout(Duration::from_secs(10), TcpStream::connect(tv.address))
        .await
        .map_err(|_| Error::Other(format!("{} didn't answer", tv.name)))??;
    let mut client = RemotePairingClient::new(RpPairingSocket::new(stream), HOST, &mut pairing);
    client.connect(|()| code(), ()).await?;
    let peer = client.paired_peer_device()?.clone();
    drop(client);

    let address = find(&pairing, tv.address.ip()).await?;
    let (tunnel, udid) = open(address, &mut pairing).await?;
    crate::write_private(&pairing_path(dir, &udid), &pairing.to_bytes())?;
    let tv = PairedTv {
        udid: udid.clone(),
        name: peer.name,
        model: peer.model,
    };
    let mut list = paired(dir);
    list.retain(|old| old.udid != udid);
    list.push(tv.clone());
    save_paired(dir, &list)?;
    Ok(Device::apple_tv(tv.name, udid, Some(tunnel)))
}

/// Reaches a paired TV on this network: finds its door by the tag only its pairing can read, opens the tunnel, and
/// gives the TV as a place to install that uses it. The tunnel lasts while this runtime runs.
pub async fn reach(dir: &Path, tv: &PairedTv) -> Result<Device, Error> {
    let mut pairing = RpPairingFile::read_from_file(pairing_path(dir, &tv.udid))
        .await
        .map_err(|_| Error::Other(format!("{} isn't paired with Sidelight", tv.name)))?;
    let address = find(&pairing, None).await.map_err(|_| {
        Error::Other(format!(
            "{} isn't on this network (it must be on, and on the same Wi-Fi as this computer)",
            tv.name
        ))
    })?;
    let (tunnel, _) = open(address, &mut pairing).await?;
    Ok(Device::apple_tv(
        tv.name.clone(),
        tv.udid.clone(),
        Some(tunnel),
    ))
}

/// `device` ready to use: an Apple TV not reached yet is reached now (its tunnel lasts while this runtime runs), and
/// any other device is as it was.
pub async fn ready(dir: &Path, device: &Device) -> Result<Device, Error> {
    if !device.apple_tv || device.tunnel.is_some() {
        return Ok(device.clone());
    }
    let tv = paired(dir)
        .into_iter()
        .find(|tv| tv.udid == device.udid)
        .ok_or_else(|| Error::Other(format!("{} isn't paired with Sidelight", device.name)))?;
    reach(dir, &tv).await
}

/// The UDIDs of the paired TVs answering on this network now.
pub async fn present(dir: &Path, wait: Duration) -> Result<Vec<String>, Error> {
    let tags: Vec<(String, Vec<u8>)> = paired(dir)
        .into_iter()
        .filter_map(|tv| {
            let bytes = std::fs::read(pairing_path(dir, &tv.udid)).ok()?;
            let irk = RpPairingFile::from_bytes(&bytes).ok()?.alt_irk?;
            Some((tv.udid, irk))
        })
        .collect();
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    let found = browse(PAIRED, wait, |_| false).await?;
    Ok(tags
        .into_iter()
        .filter(|(_, irk)| found.iter().any(|service| tagged_for(service, irk)))
        .map(|(udid, _)| udid)
        .collect())
}

/// The paired door of the TV `pairing` is for, at `near` if given (where it was just paired), else wherever it
/// answers: its Bonjour tag is checked against the pairing's key, so another TV or phone is never taken for it.
async fn find(
    pairing: &RpPairingFile,
    near: impl Into<Option<IpAddr>>,
) -> Result<SocketAddr, Error> {
    let near = near.into();
    let irk = pairing
        .alt_irk()
        .ok_or_else(|| Error::Other("the pairing has no key for finding the TV".into()))?
        .to_vec();
    let ours = |service: &ResolvedService| {
        tagged_for(service, &irk)
            && near.is_none_or(|ip| service.get_addresses().iter().any(|a| a.to_ip_addr() == ip))
    };
    let found = browse(PAIRED, Duration::from_secs(10), &ours).await?;
    found
        .iter()
        .filter(|service| ours(service))
        .find_map(address_of)
        .ok_or_else(|| Error::Other("the Apple TV isn't answering on this network".into()))
}

/// Opens the tunnel through the door at `address`, and reads the TV's UDID from its service list.
async fn open(
    address: SocketAddr,
    pairing: &mut RpPairingFile,
) -> Result<(TunnelLink, String), Error> {
    let ip = address.ip();
    let connect = move |port: u16| async move {
        let stream = TcpStream::connect(SocketAddr::new(ip, port)).await?;
        Ok(Box::new(stream) as Box<dyn ReadWrite>)
    };
    let tunnel = open_tunnel(connect, address.port(), pairing).await?;
    let udid = tunnel
        .0
        .lock()
        .await
        .1
        .properties
        .get("UniqueDeviceID")
        .and_then(|value| value.as_string())
        .map(str::to_owned)
        .ok_or_else(|| Error::Other("the Apple TV didn't give its UDID".into()))?;
    Ok((tunnel, udid))
}

fn tagged_for(service: &ResolvedService, irk: &[u8]) -> bool {
    match (text(service, "identifier"), text(service, "authTag")) {
        (Some(id), Some(tag)) => PeerDevice::validate_auth_tag(irk, &id, &tag),
        _ => false,
    }
}

fn text(service: &ResolvedService, key: &str) -> Option<String> {
    service.get_property_val_str(key).map(str::to_owned)
}

/// The instance's own name, as the TV advertises it ("Living Room").
fn instance_name(service: &ResolvedService) -> String {
    let instance = service.get_fullname().trim_end_matches(&service.ty_domain);
    instance.trim_end_matches('.').replace("\\ ", " ")
}

/// Where to reach the service: an IPv4 address first, else an IPv6 one that isn't link-local (those need the
/// network interface named too).
fn address_of(service: &ResolvedService) -> Option<SocketAddr> {
    let mut addresses: Vec<IpAddr> = service
        .get_addresses()
        .iter()
        .map(|a| a.to_ip_addr())
        .filter(|ip| match ip {
            IpAddr::V4(_) => true,
            IpAddr::V6(v6) => !v6.is_unicast_link_local(),
        })
        .collect();
    addresses.sort_by_key(IpAddr::is_ipv6);
    Some(SocketAddr::new(*addresses.first()?, service.get_port()))
}

/// Every instance of `kind` resolved within `wait`, ending early once `enough` is true of one.
async fn browse(
    kind: &str,
    wait: Duration,
    enough: impl Fn(&ResolvedService) -> bool,
) -> Result<Vec<ResolvedService>, Error> {
    let bonjour = |e: mdns_sd::Error| Error::Other(format!("Bonjour: {e}"));
    let daemon = ServiceDaemon::new().map_err(bonjour)?;
    let events = daemon.browse(kind).map_err(bonjour)?;
    let end = Instant::now() + wait;
    let mut found = Vec::new();
    while let Ok(Ok(event)) = timeout_at(end, events.recv_async()).await {
        if let ServiceEvent::ServiceResolved(service) = event {
            let done = enough(&service);
            found.push(*service);
            if done {
                break;
            }
        }
    }
    let _ = daemon.shutdown();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sidelight-tv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tv(udid: &str, name: &str) -> PairedTv {
        PairedTv {
            udid: udid.into(),
            name: name.into(),
            model: "AppleTV14,1".into(),
        }
    }

    #[test]
    fn the_list_is_kept_and_forgotten() {
        let dir = dir("list");
        assert!(paired(&dir).is_empty());
        save_paired(
            &dir,
            &[
                tv("00008110-0000000000000001", "Living Room"),
                tv("00008110-0000000000000002", "Den"),
            ],
        )
        .unwrap();
        std::fs::write(pairing_path(&dir, "00008110-0000000000000001"), b"pairing").unwrap();
        assert_eq!(paired(&dir).len(), 2);

        let binned = std::cell::RefCell::new(Vec::new());
        forget(&dir, "00008110-0000000000000001", |path| {
            binned.borrow_mut().push(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(paired(&dir), vec![tv("00008110-0000000000000002", "Den")]);
        assert_eq!(
            *binned.borrow(),
            vec![pairing_path(&dir, "00008110-0000000000000001")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn only_an_apple_tv_not_reached_yet_is_reached() {
        let dir = dir("ready");
        let mac = Device::this_mac("This Mac".into(), "00008112-0000000000000009".into());
        assert_eq!(ready(&dir, &mac).await.unwrap().udid, mac.udid);
        let unknown = tv("00008110-0000000000000003", "Bedroom").device();
        let refused = ready(&dir, &unknown).await.unwrap_err().to_string();
        assert!(
            refused.contains("Bedroom isn't paired with Sidelight"),
            "{refused}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_paired_tv_is_an_apple_tv_not_yet_reached() {
        let device = tv("00008110-0000000000000001", "Living Room").device();
        assert!(device.apple_tv);
        assert!(device.tunnel.is_none() && device.usbmuxd_device.is_none());
        assert_eq!(device.platform(), sidelight_core::developer::Platform::Tvos);
        assert_ne!(
            device.device_id,
            tv("00008110-0000000000000002", "Den").device().device_id
        );
    }
}
