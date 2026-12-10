//! `sidelight-cli mach-o`: a program's libraries, SDK version and entitlements, read or changed. One action per run, the
//! first of: --add-dylib, --replace-dylib, --list-dylibs, --sdk-version, --entitlements.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use sidelight_core::{MachO, MachOExt};

#[derive(Args)]
#[command(arg_required_else_help = true)]
pub struct MachArgs {
    #[arg(value_name = "BINARY")]
    binary: PathBuf,
    #[arg(long)]
    entitlements: bool,
    /// List all dylib dependencies
    #[arg(long)]
    list_dylibs: bool,
    /// Add a dylib dependency (e.g., @rpath/MyLib.dylib)
    #[arg(long, value_name = "DYLIB_PATH")]
    add_dylib: Option<String>,
    /// Replace an existing dylib dependency
    #[arg(long, value_names = ["OLD", "NEW"], num_args = 2)]
    replace_dylib: Option<Vec<String>>,
    /// Set the SDK version (e.g., 26.0.0)
    #[arg(long, value_name = "SDK_VERSION")]
    sdk_version: Option<String>,
}

pub async fn execute(args: MachArgs) -> Result<()> {
    let mut program = MachO::new(&args.binary)?;
    if let Some(library) = &args.add_dylib {
        program.add_dylib(library)?;
    } else if let Some([old, new]) = args.replace_dylib.as_deref() {
        program.replace_dylib(old, new)?;
    } else if args.list_dylibs {
        // A universal file's first program only
        for library in program.macho_file().nth_macho(0)?.dylib_load_paths()? {
            println!("{library}");
        }
    } else if let Some(version) = &args.sdk_version {
        program.replace_sdk_version(version)?;
    } else if let (true, Some(entitlements)) = (args.entitlements, program.entitlements()) {
        let mut xml = Vec::new();
        plist::Value::Dictionary(entitlements.clone()).to_writer_xml(&mut xml)?;
        println!("{}", String::from_utf8(xml)?);
    }
    Ok(())
}
