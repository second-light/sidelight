use std::path::{Path, PathBuf};

use apple_codesign::{MachFile, MachOBinary, UniversalBinaryBuilder};
use goblin::mach::cputype::CPU_TYPE_ARM64;
use goblin::mach::load_command::{
    CommandVariant, LC_BUILD_VERSION, LC_LAZY_LOAD_DYLIB, LC_LOAD_DYLIB, LC_LOAD_UPWARD_DYLIB,
    LC_LOAD_WEAK_DYLIB, LC_REEXPORT_DYLIB,
};
use plist::{Dictionary, Value};

use crate::Error;

/// The load commands that make the program load a library.
const LIBRARY_LOADS: [u32; 5] = [
    LC_LOAD_DYLIB,
    LC_LOAD_WEAK_DYLIB,
    LC_REEXPORT_DYLIB,
    LC_LAZY_LOAD_DYLIB,
    LC_LOAD_UPWARD_DYLIB,
];

/// A program file (one architecture or several), with the entitlements its first one was signed with.
pub struct MachO {
    path: PathBuf,
    data: Vec<u8>,
    entitlements: Option<Dictionary>,
}

impl MachO {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self, Error> {
        let path = path.as_ref().to_path_buf();
        let data = std::fs::read(&path)?;
        let entitlements = signed_entitlements(MachFile::parse(&data)?.nth_macho(0)?)?;
        Ok(Self {
            path,
            data,
            entitlements,
        })
    }

    pub fn macho_file(&self) -> MachFile<'_> {
        MachFile::parse(&self.data).expect("read once when opened")
    }

    pub fn entitlements(&self) -> &Option<Dictionary> {
        &self.entitlements
    }

    pub fn app_groups_for_entitlements(&self) -> Option<Vec<String>> {
        let groups = self
            .entitlements
            .as_ref()?
            .get("com.apple.security.application-groups")?
            .as_array()?;
        Some(
            groups
                .iter()
                .filter_map(Value::as_string)
                .map(str::to_owned)
                .collect(),
        )
    }

    /// Makes every architecture load the library at `path` (weakly), unless one already names it.
    pub fn add_dylib(&mut self, path: &str) -> Result<(), Error> {
        self.rewrite(|arch| with_library(arch, path))
    }

    /// Points every load of the library at `old_path` to `new_path`, which must fit the old command.
    pub fn replace_dylib(&mut self, old_path: &str, new_path: &str) -> Result<(), Error> {
        self.rewrite(|arch| with_library_renamed(arch, old_path, new_path))
    }

    /// Sets the SDK version (`major.minor.patch`) every architecture says it was built with.
    pub fn replace_sdk_version(&mut self, new_version: &str) -> Result<(), Error> {
        self.rewrite(|arch| with_sdk_version(arch, new_version))
    }

    /// Changes each architecture's bytes, then saves them all as one universal file.
    fn rewrite(
        &mut self,
        mut change: impl FnMut(&MachOBinary<'_>) -> Result<Vec<u8>, Error>,
    ) -> Result<(), Error> {
        let mut universal = UniversalBinaryBuilder::default();
        for arch in self.macho_file().iter_macho() {
            universal.add_binary(change(arch)?)?;
        }
        let mut data = Vec::new();
        universal.write(&mut data)?;
        std::fs::write(&self.path, &data)?;
        self.data = data;
        Ok(())
    }
}

pub trait MachOExt {
    /// The libraries this architecture loads, in its load commands' order.
    fn dylib_load_paths(&self) -> Result<Vec<String>, Error>;
}

impl MachOExt for MachOBinary<'_> {
    fn dylib_load_paths(&self) -> Result<Vec<String>, Error> {
        Ok(library_loads(self)
            .filter_map(|at| named_path(self.data, at))
            .map(str::to_owned)
            .collect())
    }
}

fn signed_entitlements(arch: &MachOBinary<'_>) -> Result<Option<Dictionary>, Error> {
    let Some(signature) = arch.code_signature()? else {
        return Ok(None);
    };
    let Ok(Some(blob)) = signature.entitlements() else {
        return Ok(None);
    };
    Ok(Value::from_reader_xml(blob.to_string().as_bytes())?.into_dictionary())
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn put_u32(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Where each load command starts.
fn commands<'a>(arch: &'a MachOBinary<'_>) -> impl Iterator<Item = usize> + 'a {
    arch.macho.load_commands.iter().map(|c| c.offset)
}

fn library_loads<'a>(arch: &'a MachOBinary<'_>) -> impl Iterator<Item = usize> + 'a {
    arch.macho
        .load_commands
        .iter()
        .filter(|c| LIBRARY_LOADS.contains(&c.command.cmd()))
        .map(|c| c.offset)
}

/// The path a load command names: library, rpath and dyld commands keep its offset from the command's start at byte 8.
/// Read up to its terminating zero, or the end of the file.
fn named_path(data: &[u8], command: usize) -> Option<&str> {
    let start = command + u32_at(data, command + 8)? as usize;
    if start >= data.len() {
        return None;
    }
    let name = data[start..].split(|&b| b == 0).next()?;
    std::str::from_utf8(name).ok()
}

/// A library command's size: its 24-byte header and the path with its terminating zero, padded to 8 bytes.
fn library_command_size(path: &str) -> usize {
    (24 + path.len() + 1).next_multiple_of(8)
}

fn with_library(arch: &MachOBinary<'_>, path: &str) -> Result<Vec<u8>, Error> {
    let mut data = arch.data.to_vec();
    // Any command naming the path counts, not only library loads: a dylib's own name or an rpath stops it too.
    if commands(arch).any(|at| named_path(arch.data, at) == Some(path)) {
        log::warn!("Dylib already exists in binary: {}", path);
        return Ok(data);
    }

    // The header: 32 bytes taken for arm64, 28 for the rest; the load commands' count and size are at 16 and 20.
    let header = if arch.macho.header.cputype == CPU_TYPE_ARM64 {
        32
    } else {
        28
    };
    let count = u32_at(&data, 16).ok_or(Error::Parse)?;
    let commands_size = u32_at(&data, 20).ok_or(Error::Parse)?;
    let end = header + commands_size as usize;

    // The new command goes in the free space between the load commands and the first segment that holds data.
    let first_data = arch
        .macho
        .load_commands
        .iter()
        .filter_map(|c| match &c.command {
            CommandVariant::Segment64(s) if s.filesize > 0 && s.fileoff > 0 => Some(s.fileoff),
            CommandVariant::Segment32(s) if s.filesize > 0 && s.fileoff > 0 => {
                Some(s.fileoff as u64)
            }
            _ => None,
        })
        .min()
        .map_or(data.len(), |offset| offset as usize);
    let size = library_command_size(path);
    if size > first_data.saturating_sub(end) {
        return Err(Error::Parse);
    }

    // dylib_command: cmd, cmdsize, the name's offset, a timestamp, the current and compatible versions (1.0.0).
    let mut command = Vec::with_capacity(size);
    for word in [LC_LOAD_WEAK_DYLIB, size as u32, 24, 2, 0x1_0000, 0x1_0000] {
        command.extend(word.to_le_bytes());
    }
    command.extend(path.as_bytes());
    command.resize(size, 0);
    data[end..end + size].copy_from_slice(&command);
    put_u32(&mut data, 16, count + 1);
    put_u32(&mut data, 20, commands_size + size as u32);
    Ok(data)
}

fn with_library_renamed(
    arch: &MachOBinary<'_>,
    old_path: &str,
    new_path: &str,
) -> Result<Vec<u8>, Error> {
    let mut data = arch.data.to_vec();
    let matches: Vec<usize> = library_loads(arch)
        .filter(|&at| named_path(arch.data, at) == Some(old_path))
        .collect();
    if matches.is_empty() {
        log::warn!(
            "No matching dylib load commands found for path: {}",
            old_path
        );
        return Ok(data);
    }

    let new_size = library_command_size(new_path) - 24;
    let old_size = library_command_size(old_path) - 24;
    for at in matches {
        // The path is written straight after the 24-byte header, in the room the command already has.
        let room = u32_at(arch.data, at + 4).ok_or(Error::Parse)? as usize - 24;
        if new_size > room {
            return Err(Error::Parse);
        }
        let name = at + 24;
        data[name..name + old_size.min(room)].fill(0);
        data[name..name + new_path.len()].copy_from_slice(new_path.as_bytes());
    }
    Ok(data)
}

fn with_sdk_version(arch: &MachOBinary<'_>, version: &str) -> Result<Vec<u8>, Error> {
    let parts: Vec<u32> = version
        .split('.')
        .map(|part| part.parse().map_err(|_| Error::Parse))
        .collect::<Result<_, _>>()?;
    let [major, minor, patch] = parts[..] else {
        return Err(Error::Parse);
    };
    let encoded = (major << 16) | (minor << 8) | patch;

    let mut data = arch.data.to_vec();
    for command in &arch.macho.load_commands {
        if command.command.cmd() == LC_BUILD_VERSION {
            // build_version_command: cmd, cmdsize, platform, minos, sdk.
            let sdk = command.offset + 16;
            if sdk + 4 > data.len() {
                return Err(Error::Parse);
            }
            put_u32(&mut data, sdk, encoded);
        }
    }
    Ok(data)
}
