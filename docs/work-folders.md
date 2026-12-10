# Work folders

To sign an app, Sidelight copies the chosen `.ipa` into a work folder in the system's temp folder and unpacks it there.
For a 4 to 5 GB game one folder holds over 12 GB: the copied `.ipa`, the unpacked and signed app, and sometimes a
re-packed `resigned.ipa`. Impactor 2.7.3 removed each kind of work folder by hand at a single point, so an error, a
quit, or any path that never reached that point left the folder behind for good. Three folders left after installs of
one large game came to 40 GB. Every work folder is now removed when its work ends, whichever way it ends, and anything
a crash or a quit leaves behind is swept away when Sidelight starts and every hour after.

## What the user sees

Nothing changes in the window; the disk space simply comes back. The work folders sit in the temp folder that
`std::env::temp_dir()` returns: `$TMPDIR` on macOS (a folder under `/var/folders/`), `%TEMP%` on Windows, `$TMPDIR` or
`/tmp` on Linux.

With `RUST_LOG=info`, Sidelight logs `Removing a work folder left behind: <path>` for each folder the sweep removes. A
removal that fails is logged as a warning, `Couldn't remove the work folder <path>: <error>`.

## The folders

| Folder | Made by | Holds | Left behind in 2.7.3 by |
|---|---|---|---|
| `plume_stage_<id>` | `Package::new`, for the chosen app file | `stage.ipa`, `Payload/`, sometimes `resigned.ipa` | any error; `sidelight-cli device --install`; quitting during or after an install. It was removed only after a finished `plumesign sign` (2.7.3's name for sidelight-cli), or when the app went back to its start screen. |
| `plume_tweak_<id>` | `Tweak::new` | the unpacked tweak | every install with a tweak or ElleKit (ElleKit's own tweak never reached the clean-up at the end of `apply`), and any tweak error |
| `plume_ellekit_<id>` | `Tweak::install_ellekit` | `ellekit.deb` | any error inside it |
| `plume_mac_stage_<id>` | `install_app_mac`, for an iOS app installed on an Apple silicon Mac | the wrapped app, until it moves to `/Applications/iOS` | every install to the Mac, as it was never removed; a failed copy left the whole app |
| `plume_device_service_<id>` | Set up of Apple's device service on Windows (`device_service_setup::set_up`) | the downloaded installer and Windows Installer's log | not in 2.7.3 |

In 2.7.3 the app's clean-up could also remove a folder still in use: going back to the start screen while an install
was running removed the install's folder from under it.

## How it works

### One type: `Stage`

All five kinds use `Stage` (`crates/sidelight_utils/src/stage.rs`). `Stage::new(kind)` makes `plume_<kind>_<id>` in the
temp folder, where `<id>` is an upper-case UUID, and dropping the `Stage` removes the folder. Every way out of the work
drops it: a finish, an error returned with `?`, a cancelled task.

`Package` holds its stage as `Arc<Stage>`, shared by every clone of the package, so the folder goes when the last clone
is dropped. A running install holds a clone, so going back to the start screen during an install no longer removes the
folder from under it; the folder goes when the install ends.

`Package::remove_package_stage`, the app's `cleanup_package_stage` and the `PLUME_DELETE_AFTER_FINISHED` variable
(which kept the folder when set) are gone. `sidelight-cli device --install` keeps its package until the install ends, as
dropping it straight after unpacking would now remove the app before it was sent.

### The lock

Each live folder holds a lock on its `.in-use` file (`File::lock`: `flock` on macOS and Linux, `LockFileEx` on
Windows). The system lets go of the lock when the program ends, however it ends, so the sweep can tell a folder in use
from one left by a crash.

The file is created and locked as `.in-use.new` and only then renamed to `.in-use`, so a `.in-use` file is never seen
unlocked while its folder is in use. If the lock can't be taken (a file system without locks), a warning is logged and
the file stays `.in-use.new`. The folder then counts as one without a lock file (below) and is never removed sooner
than a day after it last changed.

### The sweep

`remove_left_stages` runs in the Sidelight app on a thread of its own, at start-up and every hour after
(`apps/sidelight/src/main.rs`). It looks at each entry in the temp folder whose name starts with `plume_`:

- A plain file or a link named like a work folder (a symbolic link, or a junction on Windows) is skipped and never
  followed.
- `plume_trash_<id>` is a removal that stopped partway, and is removed.
- A folder of one of the five kinds:
  - with an `.in-use` file whose lock can be taken: nothing holds it, so it is removed;
  - with an `.in-use` file that is locked: it is in use, so it stays;
  - without an `.in-use` file (made by an earlier version, made where locks failed, or being made at that moment): it
    is removed once nothing in it has changed for a day.
- Anything else, such as `plume_other_`, is left alone.

### Removal

`remove` first renames the folder to `plume_trash_<id>`, then deletes it. If the deletion stops partway (a crash, or on
Windows a file held open by another program such as antivirus), what is left is named `plume_trash_` and can't pass
for a folder in use, so the next sweep finishes it. A folder that can't even be renamed (on Windows, a file in it held
open) is left whole, lock file and all, for the next sweep. The lock file is closed before the removal, as Windows
can't delete an open file.

Renaming first also means a link someone puts in a shared temp folder is moved, never followed. Linux machines with
several users share `/tmp`; the macOS and Windows temp folders belong to each user.

### In the app window

In `apps/sidelight/src/screen/mod.rs`:

- Closing the window to the menu bar or the system tray goes back to the start screen unless an install is running or
  waiting for a sign-in (`let_go_of_package`). So do an install that ends while the window is closed, a sign-in that
  ends while it is closed, and an app file that finishes loading after the window was closed. Sidelight waiting in the
  menu bar holds no copy of an app, and reopening the window shows the start screen.
- Going back to the start screen drops the old screens on another thread (`navigate_to_screen`), so the window keeps
  responding while gigabytes are deleted.
- "Quit Sidelight" in the menu bar or tray menu drops the screens before calling `process::exit`, which runs no clean-up
  of its own. If an install is still running, its copy of the package keeps the folder, and the next sweep removes it.
- A sign-in window closed with its own close button counts as a cancel (`window::Event::Closed` becomes
  `LoginCancel`), and a cancelled sign-in drops the install that was waiting for it. In 2.7.3 a cancelled sign-in
  left that install waiting, and a later sign-in in Settings started it.

### Set up on Windows

Set up of Apple's device service downloads Apple Mobile Device Support (about 40 MB) into a
`Stage::new("device_service")` folder, so quitting or a crash during Set up leaves nothing the sweep won't remove. When
installing fails, Windows Installer's log is first copied to `%TEMP%\Sidelight device service install.log`, written
over each time, so it outlives the folder. See [windows-device-service.md](windows-device-service.md).

## Limits and known issues

- The macOS Quit command (Command-Q) and logging out end Sidelight without the "Quit Sidelight" step. The lock is let go
  as the program ends, so the next sweep removes what is left.
- Only the Sidelight app sweeps. A `sidelight-cli` run removes its own folders as it ends; one that is killed leaves its
  folder until the app next starts or sweeps.
- A folder without a lock file waits a day before the sweep removes it. That covers folders from earlier versions and
  folders on file systems without locks.
- A folder held by another program on Windows stays until a sweep finds it free.
- Closing the window while an install is running keeps the folder until the install ends. This hasn't been tried with a
  real device; it rests on the same shared `Arc<Stage>` as going back to the start screen.

## How it was tested

Every run below had `TMPDIR` (or `TMP` and `TEMP` on Windows) pointing at its own empty folder, and the app ran with a
made-up home or `APPDATA` folder, so no real settings, accounts or temp files were touched.

`sign` (plumesign in 2.7.3, sidelight-cli now), built from 2.7.3 and from this version, on macOS and on Windows 11, with a tiny test app, a tiny
tweak, a broken app file (no `Info.plist`) and a bad tweak (a `.txt` file):

| Run | 2.7.3 leaves | This version leaves |
|---|---|---|
| Signed, with a tweak (so ElleKit too) | `plume_tweak_` | nothing |
| Broken app file | `plume_stage_` | nothing |
| Bad tweak | `plume_stage_` and `plume_tweak_` | nothing |

Both builds gave the same exits and errors, and their signed apps held the same files.

The app on macOS:

- At start-up it removed a crashed run's folder (a free `.in-use`), a half-removed one, an earlier version's (no lock
  file, two days old) and a `plume_trash_` one. It kept a fresh folder with no lock file, one holding only
  `.in-use.new`, an unrelated `plume_other_` folder, a plain file named `plume_stage_FILE`, and a link named
  `plume_stage_LINK` to a two-day-old folder, which was left untouched.
- Opening a tiny test app in the window made `plume_stage_<id>` holding `stage.ipa` and `.in-use`.
- Install with no Apple ID (the sign-in window opens), then the main window closed: the folder was kept, as the install
  waited for the sign-in. Then the sign-in window closed with its close button: the folder was removed at once and
  Sidelight stayed in the menu bar.
- Reopening the window showed the start screen. Opening the test app again and then choosing "Quit Sidelight" removed
  the folder.
- The lock: `sidelight-cli` signing a 500 MB test app while the app started in the same temp folder. The work folder was
  kept, signing finished with a 500 MB signed app, and nothing was left afterwards.

On Windows 11 the start-up sweep and the lock test gave the same results, with a junction (`mklink /J`) in place of the
symbolic link. A left `plume_device_service_` folder was removed at start-up, and one whose `.in-use` was held open was
kept. These Windows checks used the Windows release build. The macOS release build, opened once the same way, showed
the start screen and removed a planted left folder at start-up.

The unit tests in `stage::tests` run on macOS and Linux (they backdate folders): `left_folders_go_and_used_ones_stay`
and `set_ups_download_folder_left_by_a_quit_goes_too`. They sweep the real temp folder, as Sidelight does, so run them
with `TMPDIR` set to an empty folder:

```sh
TMPDIR=/path/to/empty/folder/ cargo test --release -p sidelight_utils --lib stage
```

## Code map

- `crates/sidelight_utils/src/stage.rs`: `Stage`, the lock, `remove_left_stages`, `remove`, the unit tests.
- `crates/sidelight_utils/src/package.rs`: `Package`, holding `Arc<Stage>`.
- `crates/sidelight_utils/src/tweak.rs`: `Tweak::new`, `Tweak::install_ellekit`.
- `crates/sidelight_utils/src/device.rs`: `install_app_mac`.
- `crates/sidelight_utils/src/device_service_setup.rs`: `set_up` (Windows).
- `apps/sidelight/src/main.rs`: the sweep's thread.
- `apps/sidelight/src/screen/mod.rs`: `let_go_of_package`, `navigate_to_screen`, Quit, the sign-in window's close.
- `apps/sidelight-cli/src/commands/device.rs`: the package kept until `device --install` ends.
- `apps/sidelight-cli/src/commands/sign.rs`: the hand removal taken out; the package lives until the command ends.
