//! An app folder and the parts inside it that are signed on their own: extensions, frameworks and libraries.

use crate::{Error, PlistInfoTrait};
use goblin::mach::{
    fat::FAT_MAGIC,
    header::{MH_MAGIC, MH_MAGIC_64},
};
use plist::Value;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// A folder with an Info.plist, or a loose library (which has none).
#[derive(Debug, Clone)]
pub struct Bundle {
    bundle_dir: PathBuf,
    bundle_type: BundleType,
    info_plist_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BundleType {
    App,
    AppExtension,
    Framework,
    Dylib,
    Unknown,
}

impl BundleType {
    /// The kind a folder's extension names; never `None`, anything unknown is `Unknown`.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "app" => Self::App,
            "appex" => Self::AppExtension,
            "framework" => Self::Framework,
            "dylib" => Self::Dylib,
            _ => Self::Unknown,
        })
    }

    /// Apps and their extensions are the parts with a profile and entitlements of their own.
    pub fn should_have_entitlements(&self) -> bool {
        matches!(self, Self::App | Self::AppExtension)
    }
}

impl Bundle {
    pub fn new<P: Into<PathBuf>>(bundle_path: P) -> Result<Self, Error> {
        let bundle_dir = bundle_path.into();
        let info_plist_path = bundle_dir.join("Info.plist");
        if !info_plist_path.exists() {
            return Err(Error::BundleInfoPlistMissing);
        }
        let extension = bundle_dir.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let bundle_type = BundleType::from_extension(extension).unwrap_or(BundleType::Unknown);
        Ok(Self { bundle_dir, bundle_type, info_plist_path })
    }

    pub fn bundle_dir(&self) -> &PathBuf {
        &self.bundle_dir
    }

    pub fn bundle_type(&self) -> &BundleType {
        &self.bundle_type
    }

    /// This bundle and every part inside it, deepest first, so each part is signed before what holds it.
    /// Parts at the same depth keep the reverse of the order they were found in.
    pub fn collect_bundles_sorted(&self) -> Result<Vec<Bundle>, Error> {
        let mut all = parts_inside(&self.bundle_dir)?;
        all.push(self.clone());
        all.sort_by_key(|b| b.bundle_dir.components().count());
        all.reverse();
        Ok(all)
    }

    /// Sets one top-level key; the file is always written back as XML.
    pub fn set_info_plist_key<V: Into<Value>>(&self, key: &str, value: V) -> Result<(), Error> {
        let mut info = Value::from_file(&self.info_plist_path)?;
        if let Some(keys) = info.as_dictionary_mut() {
            keys.insert(key.to_owned(), value.into());
        }
        info.to_file_xml(&self.info_plist_path)?;
        Ok(())
    }

    pub fn set_name(&self, new_name: &str) -> Result<(), Error> {
        self.set_info_plist_key("CFBundleDisplayName", new_name)?;
        self.set_info_plist_key("CFBundleName", new_name)
    }

    pub fn set_version(&self, new_version: &str) -> Result<(), Error> {
        self.set_info_plist_key("CFBundleShortVersionString", new_version)?;
        self.set_info_plist_key("CFBundleVersion", new_version)
    }

    /// Swaps the old ID for the new wherever it appears in the bundle's own ID and the IDs that tie a watch app
    /// or extension to its phone app. The file is written only when something changed.
    pub fn set_matching_identifier(&self, old_identifier: &str, new_identifier: &str) -> Result<(), Error> {
        let mut info = Value::from_file(&self.info_plist_path)?;
        let Some(keys) = info.as_dictionary_mut() else { return Ok(()) };
        let swap = |value: Option<&mut Value>| match value {
            Some(Value::String(id)) => {
                let swapped = id.replace(old_identifier, new_identifier);
                std::mem::replace(id, swapped) != *id
            }
            _ => false,
        };
        let mut changed = swap(keys.get_mut("CFBundleIdentifier"));
        changed |= swap(keys.get_mut("WKCompanionAppBundleIdentifier"));
        let watch_app = keys
            .get_mut("NSExtension")
            .and_then(Value::as_dictionary_mut)
            .and_then(|extension| extension.get_mut("NSExtensionAttributes"))
            .and_then(Value::as_dictionary_mut)
            .and_then(|attributes| attributes.get_mut("WKAppBundleIdentifier"));
        changed |= swap(watch_app);
        if changed {
            info.to_file_xml(&self.info_plist_path)?;
        }
        Ok(())
    }

    fn info_string(&self, key: &str) -> Option<String> {
        let info = Value::from_file(&self.info_plist_path).ok()?;
        Some(info.as_dictionary()?.get(key)?.as_string()?.to_owned())
    }
}

impl PlistInfoTrait for Bundle {
    fn get_name(&self) -> Option<String> {
        self.info_string("CFBundleDisplayName")
            .or_else(|| self.info_string("CFBundleName"))
            .or_else(|| self.get_executable())
    }

    fn get_executable(&self) -> Option<String> {
        self.info_string("CFBundleExecutable")
    }

    fn get_bundle_identifier(&self) -> Option<String> {
        self.info_string("CFBundleIdentifier")
    }

    fn get_bundle_name(&self) -> Option<String> {
        self.info_string("CFBundleName")
    }

    fn get_version(&self) -> Option<String> {
        self.info_string("CFBundleShortVersionString")
    }
}

/// Every part inside `folder`, in the order the folder lists them. Nothing inside an app is looked at here (an
/// app inside an app is found but not opened); a subfolder that can't be read is skipped.
fn parts_inside(folder: &Path) -> Result<Vec<Bundle>, Error> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if is_library(&path, name) {
                found.push(Bundle {
                    bundle_dir: path,
                    bundle_type: BundleType::Dylib,
                    info_plist_path: PathBuf::new(),
                });
                continue;
            }
            if name.contains('.') {
                if let Ok(bundle) = Bundle::new(&path) {
                    let inside = match bundle.bundle_type {
                        BundleType::App => None,
                        _ => parts_inside(&bundle.bundle_dir).ok(),
                    };
                    found.push(bundle);
                    found.extend(inside.into_iter().flatten());
                    continue;
                }
            }
        }
        if path.is_dir() {
            found.extend(parts_inside(&path).into_iter().flatten());
        }
    }
    Ok(found)
}

/// A real file (not a link) named as a library, starting with a Mach-O or universal program's magic number in
/// either byte order.
fn is_library(path: &Path, name: &str) -> bool {
    if !(name.ends_with(".dylib") || name.ends_with(".so")) || path.is_symlink() || !path.is_file() {
        return false;
    }
    let mut magic = [0; 4];
    let read = fs::File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    let known = |m: u32| matches!(m, MH_MAGIC | MH_MAGIC_64 | FAT_MAGIC);
    read.is_ok() && (known(u32::from_be_bytes(magic)) || known(u32::from_le_bytes(magic)))
}
