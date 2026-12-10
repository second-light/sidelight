//! The phone's own "find me over Wi-Fi" setting: Finder's "Show this iPhone when on Wi-Fi", iTunes' Wi-Fi sync. While
//! it's on, every computer the phone trusts finds it on the same Wi-Fi (the device menu's Wi-Fi entry).

use idevice::lockdown::LockdownClient;
use idevice::usbmuxd::UsbmuxdAddr;
use idevice::{IdeviceError, IdeviceService};
use plist::Value;

use crate::device::INSTALLATION_LABEL;
use crate::{Device, Error};

const DOMAIN: &str = "com.apple.mobile.wireless_lockdown";
const KEY: &str = "EnableWifiConnections";

impl Device {
    /// Switches the setting on if it's off, with this computer's pairing; true if it had to.
    pub async fn show_on_wifi(&self) -> Result<bool, Error> {
        let Some(device) = &self.usbmuxd_device else {
            return Err(Error::Other("Device is not connected".into()));
        };
        let addr = UsbmuxdAddr::from_env_var().unwrap_or_default();
        let record = addr.connect(0).await?.get_pair_record(&self.udid).await?;
        let mut lockdown =
            LockdownClient::connect(&device.to_provider(addr, INSTALLATION_LABEL)).await?;
        lockdown.start_session(&record).await?;
        if is_on(lockdown.get_value(Some(KEY), Some(DOMAIN)).await)? {
            return Ok(false);
        }
        lockdown.set_value(KEY, true.into(), Some(DOMAIN)).await?;
        match is_on(lockdown.get_value(Some(KEY), Some(DOMAIN)).await)? {
            true => Ok(true),
            false => Err(Error::Other(
                "the device kept its Wi-Fi connections off".into(),
            )),
        }
    }
}

/// A phone that never had the setting answers with no value: that's off.
fn is_on(answer: Result<Value, IdeviceError>) -> Result<bool, Error> {
    match answer {
        Ok(value) => Ok(value.as_boolean() == Some(true)),
        Err(IdeviceError::UnexpectedResponse(why)) if why.contains("missing Value") => Ok(false),
        Err(IdeviceError::UnknownErrorType(why)) if why.contains("MissingValue") => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_true_is_on() {
        assert!(is_on(Ok(Value::Boolean(true))).unwrap());
        assert!(!is_on(Ok(Value::Boolean(false))).unwrap());
        assert!(!is_on(Ok(Value::String("true".into()))).unwrap());
    }

    #[test]
    fn no_value_is_off_but_a_locked_phone_is_an_error() {
        let missing = IdeviceError::UnexpectedResponse("missing Value in GetValue response".into());
        assert!(!is_on(Err(missing)).unwrap());
        assert!(!is_on(Err(IdeviceError::UnknownErrorType("MissingValue".into()))).unwrap());
        assert!(is_on(Err(IdeviceError::DeviceLocked)).is_err());
    }
}
