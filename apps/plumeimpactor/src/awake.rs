//! Keeping the computer awake while a renewal is due and not yet done (docs/refresh-from-anywhere.md).
//! Only with refresh from anywhere on, and only on mains power.

/// Hold the computer awake only while all three are true.
pub fn should_hold(remote_on: bool, due_unrenewed: bool, on_mains: bool) -> bool {
    remote_on && due_unrenewed && on_mains
}

/// Keeps the computer from idle sleep until dropped.
pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    id: u32,
    #[cfg(windows)]
    stop: Option<std::sync::mpsc::Sender<()>>,
}

#[cfg(target_os = "macos")]
mod mac {
    use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        pub fn IOPMAssertionCreateWithName(
            kind: CFStringRef,
            level: u32,
            name: CFStringRef,
            id: *mut u32,
        ) -> i32;
        pub fn IOPMAssertionRelease(id: u32) -> i32;
        fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
        fn IOPSGetProvidingPowerSourceType(snapshot: CFTypeRef) -> CFStringRef;
    }

    pub fn on_mains() -> bool {
        unsafe {
            let snapshot = IOPSCopyPowerSourcesInfo();
            if snapshot.is_null() {
                return true; // no power-source information: a desktop Mac
            }
            let kind = IOPSGetProvidingPowerSourceType(snapshot);
            let mains =
                !kind.is_null() && CFString::wrap_under_get_rule(kind).to_string() == "AC Power";
            CFRelease(snapshot);
            mains
        }
    }

    pub fn hold() -> Option<u32> {
        let kind = CFString::new("PreventUserIdleSystemSleep");
        let name = CFString::new("Sidelight is renewing apps");
        let mut id = 0u32;
        let r = unsafe {
            IOPMAssertionCreateWithName(
                kind.as_concrete_TypeRef(),
                255,
                name.as_concrete_TypeRef(),
                &mut id,
            )
        };
        (r == 0).then_some(id)
    }
}

/// True on mains power (or when the computer has no battery).
pub fn on_mains() -> bool {
    #[cfg(target_os = "macos")]
    {
        mac::on_mains()
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        unsafe { GetSystemPowerStatus(&mut status) == 0 || status.ACLineStatus != 0 }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        true
    }
}

impl KeepAwake {
    pub fn hold() -> Option<KeepAwake> {
        #[cfg(target_os = "macos")]
        {
            let id = mac::hold()?;
            log::info!("Keeping the computer awake until the due apps are renewed");
            Some(KeepAwake { id })
        }
        #[cfg(windows)]
        {
            // SetThreadExecutionState holds only while its thread lives: a thread of its own.
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            let (stop, wait) = std::sync::mpsc::channel::<()>();
            std::thread::spawn(move || {
                unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                let _ = wait.recv();
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            });
            log::info!("Keeping the computer awake until the due apps are renewed");
            Some(KeepAwake { stop: Some(stop) })
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            None
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            mac::IOPMAssertionRelease(self.id);
        }
        #[cfg(windows)]
        drop(self.stop.take());
        log::info!("The computer may sleep again");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_only_when_on_due_and_on_mains() {
        for remote_on in [false, true] {
            for due in [false, true] {
                for mains in [false, true] {
                    assert_eq!(
                        should_hold(remote_on, due, mains),
                        remote_on && due && mains,
                        "{remote_on} {due} {mains}"
                    );
                }
            }
        }
    }

    /// The real assertion: `cargo test -p plumeimpactor awake -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn holds_and_lets_go() {
        let listed = || {
            let out = std::process::Command::new("pmset")
                .args(["-g", "assertions"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).contains("Sidelight is renewing apps")
        };
        println!("on mains: {}", on_mains());
        let hold = KeepAwake::hold().expect("held");
        assert!(listed());
        drop(hold);
        assert!(!listed());
    }
}
