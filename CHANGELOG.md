# Changelog

Every change since Impactor 2.7.3, the last release of the original project
([claration/impactor](https://github.com/claration/impactor)). Newest first. Each entry links to the document that
explains how the change works.

## [1.0.0]

The first release of Sidelight, built on Impactor 2.7.3.

### Added
- **Updates send only what changed.** The first install of an app sends the whole app as usual and remembers it.
  After that, only the files that changed are sent, so a large app's transfer and install take seconds instead of
  minutes (unpacking and signing take as long as before). If the copy on the device doesn't match (installed another
  way, or from another computer), the whole app is sent instead, automatically. Nothing needs switching on. In
  sidelight-cli: `--update`. ([fast-update.md](docs/fast-update.md))
- **Refresh from anywhere.** Auto Refresh can now renew apps on a phone that is away from home, over the internet,
  through Apple's RemotePairing tunnel carried by Tailscale. The phone needs the free Tailscale app and any Wi-Fi
  connection. Set it up once in Settings: switch on, scan the QR code, tap Trust on the phone.
  ([refresh-from-anywhere.md](docs/refresh-from-anywhere.md))
- **Windows without iTunes.** When Apple's device service is missing, the main page offers "Set up". Sidelight
  downloads Apple Mobile Device Support from Apple's own servers, checks Apple's signature and installs it after
  Windows asks for permission. ([windows-device-service.md](docs/windows-device-service.md))
- **Expiry warnings.** From two days before an app would stop opening, a notification says so, and the tray menu
  shows "<app>: runs out in N days". On macOS, with refresh from anywhere on and "Also remind me in the Reminders app" ticked,
  a reminder "Refresh <app> on <phone>" in Reminders reaches the phone through iCloud. It moves after every renewal,
  so it goes off, 2 days before the app stops opening, only if renewals stop. ([auto-refresh.md](docs/auto-refresh.md))
- **The computer stays awake** while an app is due for renewal and refresh from anywhere is on, on mains power.
- **Sign-in routes.** Sidelight keeps a list of anisette servers and Mac identities. When Apple refuses one route, the
  sign-in moves on to the next and remembers the one that worked. ([apple-changes.md](docs/apple-changes.md))
- **sidelight-cli `check` commands** for spotting changes on Apple's side early: the first sign-in step route by route,
  the routes in a data folder, and a test profile on a device. ([apple-changes.md](docs/apple-changes.md))
- Everything Sidelight says is translated into all 15 of its languages: its screens and Settings, Auto Refresh's
  notifications and tray menu, the sign-in's messages, and its own error messages. Technical details after an error
  (from Apple, the device, or the code underneath) stay as they came, so they can be looked up and reported; log lines
  and sidelight-cli stay in English.
- **Chinese and Japanese messages in even lines.** Their lines break between characters, as those languages are
  written, while names such as "Apple ID" stay together on one line.
- **Apple's block on an Apple ID's signing, said plainly.** When iOS refuses an install or a refresh with 0xe8008024
  ("The provisioning profile is banned") or 0xe8008018, Sidelight says in plain words that Apple has stopped that
  Apple ID signing apps, and that signing in with a different Apple ID lets you carry on. Auto Refresh then stops asking Apple for
  that Apple ID's apps, and Settings and the tray menu say so; an install from the window that goes through starts it
  again. ([troubleshooting.md](docs/troubleshooting.md), [auto-refresh.md](docs/auto-refresh.md))
- **A note on Apple's limits** under the sign-in fields, and a section on them in
  [troubleshooting.md](docs/troubleshooting.md).

### Changed
- **A new name, Sidelight, starting again at version 1.0.0,** with its own app ID (`io.github.second-light.Sidelight`)
  and data folder (`Sidelight`). On its first launch Sidelight moves Impactor's data folder (`PlumeImpactor`: sign-ins,
  apps kept for refreshing, paired phones, the Tailscale node) to its own, and takes over Impactor's Launch on Startup
  entry and, on macOS, its Reminders list, so nothing has to be set up again. Quit Impactor first: while it runs,
  Sidelight says so and closes. Impactor itself then starts afresh, with nothing set up. The programs are now
  `sidelight` (was `plumeimpactor`: the Linux install and the bare Mac download) and `sidelight-cli` (was
  `plumesign`); a Launch on Startup entry that still names the old program is pointed at the new one when it starts.
- **A new look and its own icon.** Sidelight is dark blue when the computer is in dark mode and light in light mode,
  set in the Inter typeface. Its icon replaces Impactor's on every system, in the menu bar and in the tray. The
  install screen shows the app's icon and name, Auto Refresh and the Apple ID that signs it, with every other option
  under More options. The Utilities page is gone: the chosen device and the pairing files for apps are in Settings,
  under This device and Pairing files, and Settings shows the version number; Reset Anisette Data is under
  Troubleshooting; Export P12 and Remove Account are in each account's own menu. Launch on Startup switches on by
  itself the first time Auto Refresh is used, and Settings says so. Star on GitHub and Support Sidelight (a Ko-fi
  page) are small links on the main page. Clicking the drop area opens the file picker, in place of the Import button.
- **Auto Refresh is no longer marked beta.** It carries on over Wi-Fi when the cable is pulled out, re-signs the app
  (sending only the changed files) when the device won't take a new profile, never puts back a different version over
  the one installed since, and retries a failed refresh after 30 minutes, then less often, up to every 6 hours.
  ([auto-refresh.md](docs/auto-refresh.md))
- **Keychain kept when installing over another tool's copy.** With the same Apple ID, Sidelight signs the new copy with
  the old copy's keychain access group, so apps that keep a save key in the keychain find it again. If the copy on the
  device came from another Apple ID, Sidelight asks before installing. ([keychain.md](docs/keychain.md))
- **Launch on Startup follows the app** when it is moved (into Applications on macOS, or anywhere on Windows).
- **Trust by itself.** A phone plugged in that doesn't trust the computer yet is asked to (on Windows Sidelight raises
  the "Trust This Computer?" box; macOS and Linux raise it themselves), and the main page says what to do until it does.
  An install that fails for want of trust says so in plain words. The Trust Device button is gone.
  ([trust.md](docs/trust.md))
- **Anisette data reset by itself.** When Apple's answers show the computer's sign-in identity has gone bad (-22410 or
  -45061 at the password step, or a new code asked for after two accepted ones), the sign-in gives that route a new
  identity and carries on, once. Reset Anisette Data in Settings stays as a last resort. ([sign-in.md](docs/sign-in.md))
- **Ready without the cable.** Once a phone on the cable trusts the computer, Sidelight switches on the phone's own
  setting for being found over Wi-Fi (Finder's "Show this iPhone when on Wi-Fi"), and Settings' This device says
  whether the phone can be used without the cable. Use Remote Pairing is now **Give apps the newer pairing file**: it
  is remembered between launches, and the pairing file sent after an install follows it too, with the older kind
  sent instead where the newer one can't be made. ([without-the-cable.md](docs/without-the-cable.md))
- **A locked Apple ID ends the sign-in at once** (Apple's -20209), at the password and at every code step, with how to
  unlock it at iforgot.apple.com; before, the code step kept asking for codes. ([sign-in.md](docs/sign-in.md))

### Fixed
- **No Dock icon while Sidelight waits in the menu bar.** Started with `--tray` (Launch on Startup, or a restart
  after an update), Impactor showed a Dock icon with no window behind it; Sidelight now shows one only while its
  window is open. (macOS)
- **When an Apple ID has no room for another certificate, only Sidelight's own is revoked.** Impactor revoked the
  first certificate in Apple's list, whichever tool had made it (Xcode's, say), and could keep trying to revoke the
  same one again and again. Sidelight now revokes only certificates under its own machine name ("AltStore", the
  name AltServer also uses), the one running out soonest first, each tried once. The question names the date it runs
  out. When only other tools' certificates are left, Sidelight names those tools and leaves them alone.
- **Sign-in loop.** The verification code never arrived, or the code box kept coming back, and accounts that only get
  codes by text message couldn't sign in. The anisette server reported an old macOS, which Apple now refuses; Sidelight
  presents a current Mac instead. First reported on the original project as
  [issue 305](https://github.com/claration/impactor/issues/305). ([sign-in.md](docs/sign-in.md))
- **Two-factor codes.** A wrong, mistyped or late code now asks again with Apple's reason instead of getting stuck. A
  text Apple says it sent, or says is "too many", goes to the code box instead of failing. No more silent quits or
  endless "Logging in...". ([sign-in.md](docs/sign-in.md))
- **Gigabytes left in the temp folder.** Every install left a staged copy of the app behind (12 to 16 GB each for a
  large game). Each copy now goes as soon as its install ends, and copies left by a crash or by older versions are
  removed at start-up and every hour. ([work-folders.md](docs/work-folders.md))
- **Phones gone on Windows until Impactor was restarted.** When Apple's device service stopped, restarted or was
  replaced (opening iTunes can swap it for the Microsoft Store version), Impactor listed no phone, even plugged in.
  It now follows the service and lists the phones again by itself.
  ([windows-device-service.md](docs/windows-device-service.md))
- **"Successfully refreshed", yet the app wouldn't open,** after Impactor had made a new certificate: only new
  profiles were sent to an app signed with the old certificate. The app is now signed again.
  ([auto-refresh.md](docs/auto-refresh.md))
- **Two C runtimes on Windows.** One part of the anisette code named Windows' newer C runtime, so each program took
  some memory functions from it and the rest from the older runtime everything else is built for. Memory handed back
  to the wrong runtime corrupts the heap and can crash the program. Everything now uses the one runtime.
- **sidelight-cli:**
  - `sign --register-and-install` with `--pem` or ad hoc now honours `--update` and `--mac`; with `--mac` it used
    to fail after signing ("Device is not connected via USB").
  - `account certificates --type` and `account devices --platform` filter the list; they were accepted and ignored.
  - With no phone connected, the hint names `--udid` (it named `--device-udid`, which doesn't exist).
  - `device` works in debug builds off Apple-silicon Macs (clap's check stopped it before).
  - `mach-o --list-dylibs` on a file it can't read, and a pairing record path that isn't valid text, give an error
    instead of crashing.
- Closing the window to the tray now lets go of the chosen app, so its files can be removed.
- On macOS, start-up no longer looks the app up by name through AppleScript (the answer was never used). When macOS
  didn't know the app yet, for example run from a build folder, it asked "Where is Impactor?" and start-up waited.

### Dependencies
- `jktcp` (the tunnel's TCP stack) raised from 0.1.2 to 0.1.8. New Rust crates: `tokio-socks`, `qrcode`, `trash`, `objc2-event-kit`,
  `windows-registry`, `unicode-width`, `unicode-linebreak` (already used inside cosmic-text), and chrono's
  `unstable-locales` feature.
- New Go helper `sidelight-tailnet`, built on Tailscale's `tsnet` (BSD-3-Clause). The licences of all its modules are
  in `tools/sidelight-tailnet/THIRD_PARTY_LICENSES.txt`.
