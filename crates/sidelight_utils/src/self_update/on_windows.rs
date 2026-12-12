//! Windows' update: the installer in its update mode, or the portable copy's new program started.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

pub use crate::device_service_setup::on_windows::hold;
use crate::device_service_setup::on_windows::run_as_admin;

use super::UpdateError;

/// Starts the installer's update mode for the copy in `place`, once allowed; it waits for this copy to quit.
pub fn run_installer(setup: &Path, place: &Path) -> Result<(), UpdateError> {
    // NSIS takes the folder last and unquoted, spaces and all.
    let mut parameters = std::ffi::OsString::from("/S /UPDATE /D=");
    parameters.push(place);
    match run_as_admin(setup.as_os_str(), &parameters) {
        Ok(process) => {
            unsafe { CloseHandle(process) };
            Ok(())
        }
        Err(None) => Err(UpdateError::NotAllowed),
        Err(Some(error)) => Err(UpdateError::Replacing(format!("Windows error {error}"))),
    }
}

/// Starts the new portable copy, told to wait for this one to quit.
pub fn start_after_this(program: &Path) -> std::io::Result<()> {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    Command::new(program)
        .args(["--after-update", &std::process::id().to_string()])
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
}

/// Waits up to `seconds` for process `pid` to end; true once it has.
pub fn wait_for_exit(pid: u32, seconds: u32) -> bool {
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if process.is_null() {
        return true;
    }
    let ended = unsafe { WaitForSingleObject(process, seconds * 1000) } == WAIT_OBJECT_0;
    unsafe { CloseHandle(process) };
    ended
}
