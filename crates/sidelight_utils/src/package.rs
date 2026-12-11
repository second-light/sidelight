//! An .ipa file: a zip whose Payload folder holds the app. It is copied into a work folder first, so the
//! original can be moved or deleted while it is signed, and everything made from it goes in that folder too.

use crate::{Bundle, Error, PlistInfoTrait, SignerApp, SignerOptions, cgbi, stage::Stage};
use plist::{Dictionary, Value};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

#[derive(Debug, Clone)]
pub struct Package {
    package_file: PathBuf,
    /// The work folder, removed once the last copy of this package is dropped.
    stage: Arc<Stage>,
    info: Dictionary,
    entries: Vec<String>,
    pub app_icon_data: Option<Vec<u8>>,
}

impl Package {
    pub fn new(package_file: PathBuf) -> Result<Self, Error> {
        let stage = Stage::new("stage")?;
        let copy = stage.path().join("stage.ipa");
        fs::copy(&package_file, &copy)?;

        let mut zip = ZipArchive::new(fs::File::open(&copy)?)?;
        let entries: Vec<String> = (0..zip.len())
            .filter_map(|i| Some(zip.by_index(i).ok()?.name().to_owned()))
            .collect();
        let info_path = app_info_plist(&entries).ok_or(Error::PackageInfoPlistMissing)?;
        let info: Dictionary = plist::from_bytes(&read_entry(&mut zip, info_path)?)?;
        let app_folder = info_path.trim_end_matches("/Info.plist").to_owned();
        let app_icon_data = icon(&mut zip, &app_folder, &info);

        Ok(Self {
            package_file: copy,
            stage: Arc::new(stage),
            info,
            entries,
            app_icon_data,
        })
    }

    /// The copy in the work folder.
    pub fn package_file(&self) -> &PathBuf {
        &self.package_file
    }

    /// Unpacks the package into its work folder and returns the app in Payload.
    pub fn get_package_bundle(&self) -> Result<Bundle, Error> {
        ZipArchive::new(fs::File::open(&self.package_file)?)?.extract(self.stage.path())?;
        let app = fs::read_dir(self.payload())?
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.is_dir() && path.extension().is_some_and(|e| e == "app"))
            .ok_or(Error::PackageInfoPlistMissing)?;
        Bundle::new(app)
    }

    /// The file to install or export: a fresh .ipa of the unpacked Payload when `path` is a folder (the signed
    /// app), otherwise the copy as it came. Both are in the work folder, so use it before the package is dropped.
    pub fn get_archive_based_on_path(&self, path: &PathBuf) -> Result<PathBuf, Error> {
        if !path.is_dir() {
            return Ok(self.package_file.clone());
        }
        let out = self.stage.path().join("resigned.ipa");
        let mut zip = ZipWriter::new(fs::File::create(&out)?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        add_folder(&mut zip, &self.payload(), self.stage.path(), options)?;
        zip.finish()?;
        Ok(out)
    }

    /// Starts the choices afresh for the kind of app this is: LiveContainer with SideStore inside is told by
    /// SideStore's framework, every other kind by its bundle ID.
    pub fn load_into_signer_options(&self, settings: &mut SignerOptions) {
        let app = if self
            .entries
            .iter()
            .any(|e| e.contains("SideStoreApp.framework"))
        {
            SignerApp::LiveContainerAndSideStore
        } else {
            SignerApp::from_bundle_identifier(self.get_bundle_identifier())
        };
        *settings = SignerOptions::new_for_app(app);
    }

    fn payload(&self) -> PathBuf {
        self.stage.path().join("Payload")
    }
}

impl PlistInfoTrait for Package {
    fn info_string(&self, key: &str) -> Option<String> {
        Some(self.info.get(key)?.as_string()?.to_owned())
    }
}

/// The app's own Info.plist: `Payload/<app>/Info.plist`, the first listed if there are several.
fn app_info_plist(entries: &[String]) -> Option<&str> {
    entries.iter().map(String::as_str).find(|e| {
        e.starts_with("Payload/") && e.ends_with("/Info.plist") && e.matches('/').count() == 2
    })
}

fn read_entry(zip: &mut ZipArchive<fs::File>, name: &str) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    zip.by_name(name)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The app's icon as an ordinary PNG. Names come from the iPhone icons, then the iPad's, then the old
/// top-level list; each is tried at 3x, 2x, 1x and plain, and the first file with anything in it is used.
fn icon(zip: &mut ZipArchive<fs::File>, app_folder: &str, info: &Dictionary) -> Option<Vec<u8>> {
    let strings = |list: Option<&Value>| {
        let list = list
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        list.iter()
            .filter_map(Value::as_string)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let primary = |key: &str| {
        let icons = info.get(key).and_then(Value::as_dictionary);
        let primary = icons
            .and_then(|d| d.get("CFBundlePrimaryIcon"))
            .and_then(Value::as_dictionary);
        strings(primary.and_then(|d| d.get("CFBundleIconFiles")))
    };
    let mut names: Vec<String> = Vec::new();
    for name in [
        primary("CFBundleIcons"),
        primary("CFBundleIcons~ipad"),
        strings(info.get("CFBundleIconFiles")),
    ]
    .concat()
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }

    let candidates = names.iter().flat_map(|name| {
        ["@3x.png", "@2x.png", "@1x.png", ".png"].map(|scale| format!("{app_folder}/{name}{scale}"))
    });
    candidates
        .filter_map(|path| read_entry(zip, &path).ok())
        .find(|png| !png.is_empty())
        .map(cgbi::normalize)
}

/// Adds everything under `folder` to the zip, named from `root` with forward slashes, in the order the
/// folder lists it: files compressed, folders as their own entries.
fn add_folder(
    zip: &mut ZipWriter<fs::File>,
    folder: &Path,
    root: &Path,
    options: SimpleFileOptions,
) -> Result<(), Error> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| Error::PackageInfoPlistMissing)?;
        let name = relative.to_string_lossy().replace('\\', "/");
        if path.is_file() {
            zip.start_file(name, options)?;
            io::copy(&mut fs::File::open(&path)?, zip)?;
        } else if path.is_dir() {
            zip.add_directory(name, options)?;
            add_folder(zip, &path, root, options)?;
        }
    }
    Ok(())
}
