//! The Windows-only steps of setting up Apple's device service: is it there, is the download Apple's, install it.

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, HANDLE};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_ATTR_TYPE, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::SetupError;

/// Apple Mobile Device Support registers this service. The Microsoft Store iTunes' device process doesn't.
pub fn installed() -> bool {
    windows_registry::LOCAL_MACHINE
        .open(r"SYSTEM\CurrentControlSet\Services\Apple Mobile Device Service")
        .is_ok()
}

/// Whether this PC can take Apple's package. Windows keeps the PC's own processor here, even for a program it emulates;
/// if it can't be read, the PC is taken to be the usual kind.
pub fn supported() -> bool {
    let key = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    match windows_registry::LOCAL_MACHINE
        .open(key)
        .and_then(|key| key.get_string("PROCESSOR_ARCHITECTURE"))
    {
        Ok(native) => super::package_runs_on(&native),
        Err(_) => true,
    }
}

/// Opens the download so nothing else can change or replace it until it is installed; others may only read it.
pub fn hold(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

/// Whether Windows trusts the file's signature and the signer is Apple Inc. (`held` is the file `hold` opened).
pub fn signed_by_apple(held: &File, path: &Path) -> Result<(), SetupError> {
    let path = wide(path.as_os_str());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: held.as_raw_handle() as HANDLE,
        pgKnownSubject: null_mut(),
    };
    // SAFETY: every field of WINTRUST_DATA is a number or a pointer, for which zero is "not given".
    let mut data: WINTRUST_DATA = unsafe { zeroed() };
    data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut file };
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data`, `file` and `path` outlive both calls; the second frees what the first kept.
    let trusted = unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) } == 0;
    let apple = trusted && signer_is_apple(data.hWVTStateData);
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    if apple {
        Ok(())
    } else {
        Err(SetupError::NotApple)
    }
}

/// The signing certificate's name and organisation are both "Apple Inc.".
fn signer_is_apple(state: HANDLE) -> bool {
    // SAFETY: `state` comes from a successful WinVerifyTrust that hasn't been closed yet; each pointer is checked.
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return false;
        }
        let certificate = (*(*signer).pasCertChain).pCert;
        !certificate.is_null()
            && name(certificate, CERT_NAME_SIMPLE_DISPLAY_TYPE, null()) == "Apple Inc."
            && name(
                certificate,
                CERT_NAME_ATTR_TYPE,
                szOID_ORGANIZATION_NAME as *const c_void,
            ) == "Apple Inc."
    }
}

/// SAFETY: `certificate` must point to a live certificate.
unsafe fn name(certificate: *const CERT_CONTEXT, kind: u32, which: *const c_void) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe {
        CertGetNameStringW(
            certificate,
            kind,
            0,
            which,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    };
    // The length counts the closing zero.
    String::from_utf16_lossy(&buffer[..(length as usize).saturating_sub(1)])
}

/// Runs Windows Installer on `msi`, silently, after Windows asks the user to allow it; `allowed` is told once they
/// have. Windows Installer's own log goes to `log`. Blocks until the installer ends.
pub fn install(msi: &Path, log: &Path, allowed: impl FnOnce()) -> Result<(), SetupError> {
    let mut parameters = std::ffi::OsString::from("/i \"");
    parameters.push(msi);
    parameters.push("\" /qn /norestart /l*v \"");
    parameters.push(log);
    parameters.push("\"");
    let process = match run_as_admin(msiexec().as_os_str(), &parameters) {
        Ok(process) => process,
        Err(None) => return Err(SetupError::NotAllowed),
        Err(Some(error)) => return Err(SetupError::InstallFailed(error)),
    };
    allowed();
    let mut code = u32::MAX;
    // SAFETY: the process handle is ours to wait on and close.
    unsafe {
        WaitForSingleObject(process, INFINITE);
        GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
    }
    match code {
        0 | 3010 => Ok(()), // 3010: installed; Windows wants a restart, which it doesn't need for phones.
        1602 => Err(SetupError::NotAllowed),
        1618 => Err(SetupError::InstallInProgress),
        code => Err(SetupError::InstallFailed(code)),
    }
}

/// Starts `program` with `parameters`, hidden, once Windows has asked the user to allow it, and gives its process
/// (the caller closes it). Returns once the user has answered: `Err(None)` if they said no, else Windows' error.
pub(crate) fn run_as_admin(program: &OsStr, parameters: &OsStr) -> Result<HANDLE, Option<u32>> {
    let (verb, program, parameters) = (wide(OsStr::new("runas")), wide(program), wide(parameters));
    // SAFETY: COM is set up for this thread only and undone below if this call did it.
    let com = unsafe {
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    } >= 0;
    // SAFETY: every field of SHELLEXECUTEINFOW is a number or a pointer, for which zero is "not given".
    let mut run: SHELLEXECUTEINFOW = unsafe { zeroed() };
    run.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    run.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    run.lpVerb = verb.as_ptr();
    run.lpFile = program.as_ptr();
    run.lpParameters = parameters.as_ptr();
    run.nShow = SW_HIDE;
    // SAFETY: the strings outlive the call. It returns once the user has answered Windows' prompt.
    let started = unsafe { ShellExecuteExW(&mut run) } != 0;
    let error = unsafe { GetLastError() };
    if com {
        unsafe { CoUninitialize() };
    }
    match (started, run.hProcess.is_null()) {
        (true, false) => Ok(run.hProcess),
        (true, true) => Err(Some(u32::MAX)),
        (false, _) if error == ERROR_CANCELLED => Err(None),
        (false, _) => Err(Some(error)),
    }
}

/// Windows' own msiexec, never one found on the search path.
fn msiexec() -> PathBuf {
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer's length is given.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let system = if length > 0 && length < buffer.len() {
        PathBuf::from(String::from_utf16_lossy(&buffer[..length]))
    } else {
        PathBuf::from(r"C:\Windows\System32")
    };
    system.join("msiexec.exe")
}

pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::{CATALOGUE_URL, FILE_NAME, download, find_installer, web_client};
    use super::*;

    /// A folder of its own for the test, binned at the end.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let folder =
                std::env::temp_dir().join(format!("sidelight-setup-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&folder).unwrap();
            Scratch(folder)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_signed_by_nobody_is_refused() {
        let scratch = Scratch::new();
        let file = scratch.0.join(FILE_NAME);
        std::fs::write(&file, vec![7u8; 100_000]).unwrap();
        let held = hold(&file).unwrap();
        assert!(matches!(
            signed_by_apple(&held, &file),
            Err(SetupError::NotApple)
        ));
    }

    #[test]
    fn a_file_signed_by_someone_else_is_refused() {
        // Edge, on every Windows 10 and 11, carries Microsoft's own signature, which Windows trusts.
        let edge = Path::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        let held = File::open(edge).expect("Edge's program");
        assert!(matches!(
            signed_by_apple(&held, edge),
            Err(SetupError::NotApple)
        ));
    }

    #[test]
    fn a_held_download_cant_be_changed_or_removed_but_can_be_read() {
        let scratch = Scratch::new();
        let file = scratch.0.join(FILE_NAME);
        std::fs::write(&file, b"installer").unwrap();
        let held = hold(&file).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(std::fs::remove_file(&file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"installer");
        drop(held);
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "an x64 PC's test")]
    fn this_x64_pc_can_take_apples_package() {
        assert!(supported());
    }

    #[test]
    fn the_installer_is_run_by_windows_own_msiexec() {
        let msiexec = msiexec();
        // Windows names its own folder `system32` or `System32`; its file names ignore case.
        let name = msiexec.to_string_lossy().to_lowercase();
        assert!(
            name.ends_with(r"\system32\msiexec.exe"),
            "{}",
            msiexec.display()
        );
        assert!(msiexec.is_file());
    }

    #[test]
    #[ignore = "downloads Apple's installer, about 40 MB, from Apple"]
    fn apples_own_installer_passes_and_a_copy_changed_by_one_byte_does_not() {
        let scratch = Scratch::new();
        let file = scratch.0.join(FILE_NAME);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let client = web_client().unwrap();
            let installer = find_installer(&client, CATALOGUE_URL).await.unwrap();
            download(&client, &installer, &file, |_| {}).await.unwrap();
        });
        let held = hold(&file).unwrap();
        signed_by_apple(&held, &file).expect("Apple's own installer");

        let changed = scratch.0.join("changed.msi");
        let mut bytes = std::fs::read(&file).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        std::fs::write(&changed, bytes).unwrap();
        let held = hold(&changed).unwrap();
        assert!(matches!(
            signed_by_apple(&held, &changed),
            Err(SetupError::NotApple)
        ));
    }
}
