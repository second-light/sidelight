# Changelog

Every change since Impactor 2.7.3, the last release of the original project
([claration/impactor](https://github.com/claration/impactor)). Newest first. Each entry links to the document that
explains how the change works.

## [Unreleased]

The first release of this fork, built on Impactor 2.7.3.

### Added
- **"This is an update" option when installing.** The first install sends the whole app as usual and remembers it.
  After that, only the files that changed are sent, so a large app's transfer and install take seconds instead of minutes (unpacking and
  signing take as long as before). If the copy
  on the device doesn't match (installed another way, or from another computer), the whole app is sent again
  automatically. In plumesign: `--update`, with `--apple-id`. ([fast-update.md](docs/fast-update.md))
- **Refresh from anywhere.** Auto Refresh can now renew apps on a phone that is away from home, over the internet,
  through Apple's RemotePairing tunnel carried by Tailscale. The phone needs the free Tailscale app and any Wi-Fi
  connection. Set it up once in Settings: switch on, scan the QR code, tap Trust on the phone.
  ([refresh-from-anywhere.md](docs/refresh-from-anywhere.md))
- **Windows without iTunes.** When Apple's device service is missing, the main page offers "Set up". Impactor
  downloads Apple Mobile Device Support from Apple's own servers, checks Apple's signature and installs it after
  Windows asks for permission. ([windows-device-service.md](docs/windows-device-service.md))
- **Expiry warnings.** From two days before an app would stop opening, a notification says so, and the tray menu
  shows "<app>: runs out in N days". On macOS, with refresh from anywhere on and "Also remind me in the Reminders app" ticked,
  a reminder "Refresh <app> on <phone>" in Reminders reaches the phone through iCloud. It moves after every renewal,
  so it goes off, 2 days before the app stops opening, only if renewals stop. ([auto-refresh.md](docs/auto-refresh.md))
- **The computer stays awake** while an app is due for renewal and refresh from anywhere is on, on mains power.
- **Sign-in routes.** Impactor keeps a list of anisette servers and Mac identities. When Apple refuses one route, the
  sign-in moves on to the next and remembers the one that worked. ([apple-changes.md](docs/apple-changes.md))
- **plumesign `check` commands** for spotting changes on Apple's side early: the first sign-in step route by route,
  the routes in a data folder, and a test profile on a device. ([apple-changes.md](docs/apple-changes.md))
- New text on Impactor's screens and in Settings is translated into all 15 of its languages. Auto Refresh's
  notifications and tray-menu lines, the "Installed with another Apple ID" and Launch on Startup messages, the
  sign-in's messages and some error messages are in English only.

### Changed
- **Auto Refresh is no longer marked beta.** It carries on over Wi-Fi when the cable is pulled out, re-signs the app
  (sending only the changed files) when the device won't take a new profile, never puts back a different version over
  the one installed since, and retries a failed refresh after 30 minutes, then less often, up to every 6 hours.
  ([auto-refresh.md](docs/auto-refresh.md))
- **Keychain kept when installing over another tool's copy.** With the same Apple ID, Impactor signs the new copy with
  the old copy's keychain access group, so apps that keep a save key in the keychain find it again. If the copy on the
  device came from another Apple ID, Impactor asks before installing. ([keychain.md](docs/keychain.md))
- **Launch on Startup follows the app** when it is moved (into Applications on macOS, or anywhere on Windows).

### Fixed
- **Sign-in loop.** The verification code never arrived, or the code box kept coming back, and accounts that only get
  codes by text message couldn't sign in. The anisette server reported an old macOS, which Apple now refuses; Impactor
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
- Closing the window to the tray now lets go of the chosen app, so its files can be removed.

### Dependencies
- `jktcp` (the tunnel's TCP stack) raised from 0.1.2 to 0.1.8. New Rust crates: `tokio-socks`, `qrcode`, `trash`, `objc2-event-kit`,
  `windows-registry`, `unicode-width`, and chrono's `unstable-locales` feature.
- New Go helper `impactor-tailnet`, built on Tailscale's `tsnet` (BSD-3-Clause). The licences of all its modules are
  in `tools/impactor-tailnet/THIRD_PARTY_LICENSES.txt`.
