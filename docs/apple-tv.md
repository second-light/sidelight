# Apple TV

Sidelight installs apps on an Apple TV over Wi-Fi. An Apple TV has no port for a cable, and Apple's device service
on the computer never lists one as a device it can reach, so Sidelight pairs with the TV itself, the way Xcode does,
and installs through that pairing. Auto Refresh renews the apps it installs there too.

## Using it

1. On the Apple TV, open Settings, then Remotes and Devices, then Remote App and Devices, and stay on that page.
2. In Sidelight, open the device menu and choose **Add an Apple TV…**. Sidelight looks for a TV showing that page on
   the same Wi-Fi as the computer; with more than one, it lists them to choose from.
3. The TV shows a six-digit code. Type it into Sidelight and choose **Pair**.

The TV is then listed in the device menu, marked Wi-Fi, whenever it's on the same network, and is used like a phone:
drop an app, choose Install. Apps built for tvOS are needed (an iPhone app won't install on a TV).

The TV can be asleep: one turned off from its remote still answers on the network, and installs and refreshes reach
it in about a second. It has to stay plugged in to power and on the same Wi-Fi as the computer. Settings' This device
has **Forget This Apple TV** for a chosen TV: Sidelight drops its pairing (the file goes to the Bin) and stops listing
it until it's paired again. The TV keeps its own entry for the computer; it can be removed on the TV under Remote App
and Devices.

The command-line tool does the same: `sidelight-cli apple-tv pair` (it asks for the code), `apple-tv list`,
`apple-tv forget <UDID>`; once paired, `sidelight-cli sign --register-and-install --udid <UDID> ...` installs there.

## How it works

- **Finding the TV.** On its pairing page the TV advertises `_remotepairing-manual-pairing._tcp` over Bonjour, with
  its name and model in the record (`apple_tv::waiting`). Once paired, it advertises `_remotepairing._tcp` under a
  name that changes; Sidelight knows its own TV by the record's `authTag`, which only a holder of the pairing can
  check (`apple_tv::find`).
- **Pairing.** Sidelight asks the TV to pair (`setupManualPairing`); the TV shows its code and answers with its SRP
  salt and key, and the code typed in proves the computer to it (`RemotePairingClient` in idevice). The pairing is kept
  as `plume_<UDID>.plist` beside the settings, readable by the owner only, and the TV's name and model in
  `apple-tvs.json` (`apple_tv::pair`, `paired`).
- **Reaching it.** The pairing opens an encrypted tunnel to the TV, and its service list (RSD) gives the TV's UDID
  and the ports of the services an install needs: file transfer (AFC), the installer and the profile service
  (`apple_tv::open`). The tunnel lasts while the work that opened it runs, so the device menu lists a TV without one
  and each install or refresh reaches the TV as it starts (`apple_tv::ready`). Sidelight looks for paired TVs on the
  network every 15 seconds, and takes one off the menu after two looks in a row miss it.
- **Apple's side.** For an Apple TV, Apple's developer service needs two more fields when a device is registered and
  a profile is made: `DTDK_Platform: tvos` and `subPlatform: tvOS` (`Platform::Tvos`; seen first in SideStore's
  AltSign). Apple then lists the device with `device_class: tvOS`, and the profiles it gives are Apple TV profiles.
  Which one a signing asks for follows the app's own Info.plist (`DTPlatformName`: `appletvos`).
- **Not listed twice.** While the TV shows its pairing page, Apple's device service on the computer also lists it,
  under a made-up number built from its network address. Nothing can be installed through that entry, so Sidelight
  leaves it out of the device menu (`device_watch::waiting_to_pair`).

## Limits and known issues

- **Home network only.** Refresh from anywhere (Tailscale) doesn't cover Apple TVs: a TV is reached on the same Wi-Fi
  as the computer. Settings' refresh-from-anywhere lists leave TVs out.
- **Pairing files.** Install Pairing and the app list in Settings' Pairing files use Apple's device service, which
  can't reach a TV, so they aren't shown for one.
- **A refused code.** If the TV refuses the code (mistyped, or typed after the TV has moved on), Sidelight says it
  couldn't pair and offers Try again, which asks the TV for a new code.
- **Two computers' names.** Each pairing adds an entry on the TV; pairing again (after Forget, or from a fresh
  settings folder) adds another.

## How it was tested

On an Apple TV 4K (3rd generation, AppleTV14,1) running tvOS 26, from a Mac, December 2026:

- pairing with the code, from the command-line tool and from the app's Add an Apple TV box (one refused code, then a
  new one that paired);
- installing a small tvOS test app, awake and asleep (turned off from the remote): registered as tvOS, an Apple TV
  profile, about 6 to 8 seconds each;
- Auto Refresh: the app kept for refreshing with the TV, and Refresh Now renewing its profile on the TV in 7 seconds;
- the app finding a paired TV on the network within 4 seconds of starting;
- tests: `apple_tv` (the list and forgetting, reaching only a TV not reached yet), `device_watch` (a TV on its pairing
  page not listed), the developer-service requests for an Apple TV (`developer_services_for_an_apple_tv`), Apple TV
  profiles for Apple TV apps (`apple_tv_apps_get_apple_tv_profiles`), the pairing box's steps (`tv_pairing`), and
  refresh from anywhere leaving TVs out (`an_apple_tv_is_not_reached_through_tailscale`).
