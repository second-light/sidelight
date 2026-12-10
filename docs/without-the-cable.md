# Without the cable

A phone that trusts the computer can be installed to over Wi-Fi: on the same network, it shows in the device menu
marked Wi-Fi (Apple's device service lists it as a network device), and everything works as on the cable. For that,
the phone's own "find me over Wi-Fi" setting has to be on: Finder's "Show this iPhone when on Wi-Fi", iTunes' "Sync
with this iPhone over Wi-Fi". Impactor 2.7.3 never switched it on, and its Use Remote Pairing switch, which reads like
this feature, only chose the kind of pairing file apps get. This version switches the setting on by itself, says in
Settings whether the phone can be used without the cable, and names the switch for what it does.

## Using it

Plug the phone in once with a cable and tap Trust if it asks ([trust.md](trust.md)). Sidelight then switches the
setting on, if it isn't already, and Settings' This device shows a Wi-Fi row:

| The row says | When |
|---|---|
| Ready without the cable | The setting is on, or the phone is on Wi-Fi now. On the same Wi-Fi, it shows in the device menu marked Wi-Fi. |
| Checking… | Just trusted; the setting is being read. |
| Not set up yet | On the cable, not trusting the computer yet. It sets itself up once it does. |
| Couldn't switch it on | The phone didn't answer in three tries, 20 seconds each, 15 seconds apart (why is in the log). Unplug it and plug it in again to try again. |

The phone keeps the setting, so every computer it trusts finds it over Wi-Fi from then on. Away from home,
[refresh from anywhere](refresh-from-anywhere.md) is the way, not this.

## The pairing-file switch

Settings' Pairing files starts with **Give apps the newer pairing file** (Impactor's "Use Remote Pairing (17.4+)").
It chooses what Install Pairing puts into apps that take a pairing file (SideStore, LiveContainer, StikDebug and the
like):

- Off: the computer's own pairing record, with the phone's Wi-Fi debugging switched on (`Device::install_pairing_record`).
- On: a RemotePairing file, for apps that need it on iOS 17.4 and later; the same file refresh from anywhere uses,
  made with one Trust tap the first time (`Device::install_remote_pairing_record`).

It is remembered between launches (`newer_pairing_files` in the settings file), and the file sent by itself after an
app is installed follows it too. With it on, that file is sent on a thread of its own, so an install never waits for
a Trust tap. It waits for any pairing refresh from anywhere is making for the same phone, so the phone is asked to
Trust once. If the newer file can't be made (iOS before 17.4, Don't Trust, or no answer within 3 minutes), the app
gets the computer's own pairing record instead, as before; both outcomes go in the log.

## How it works

Once the Trust watch says a phone on the cable trusts the computer (`Message::Trust`), Sidelight opens a session with
the phone's lockdown service using the computer's pairing record, reads `EnableWifiConnections` in the
`com.apple.mobile.wireless_lockdown` domain, and sets it to true if it isn't (`Device::show_on_wifi`), reading it back
to be sure. A phone that never had the setting answers with no value, which counts as off. The answer goes to Settings'
row by the phone's UDID, so the row stays right when the phone is listed twice (cable and Wi-Fi). A phone listed only
over Wi-Fi is ready by definition: the device service lists it there only when the setting is on and it trusts the
computer.

Nothing is changed on a phone that already has the setting on, and nothing is ever switched off.

### Previewing the row
In a build made with `SIDELIGHT_TEST_SWITCHES` set at compile time, `SIDELIGHT_PREVIEW_WIFI` = `checking`, `waiting` or
`failed` shows that state for the made-up iPhone on the Settings boards (otherwise ready). Release builds ignore it.

## Limits and known issues

- Apple's device service lists a phone over Wi-Fi only while both are on the same network.
- On Windows a phone with the setting on has at times been missing from the list over Wi-Fi while another was listed;
  the cause isn't known yet.
- On Linux, usbmuxd lists phones over Wi-Fi only with a Wi-Fi helper such as netmuxd; the row can say "Ready without
  the cable" while the device menu never shows the phone over Wi-Fi.
- The setting is switched on each time the phone trusts the computer on the cable, so turning it off in Finder or
  iTunes lasts only until the phone is next plugged in here.
- Each answer is kept for the plug-in it came from: one from a cable that has since been pulled, or plugged in again,
  is left out.

## How it was tested
- Unit tests: only a true answer is on, no value is off and a locked phone is an error (`only_true_is_on`,
  `no_value_is_off_but_a_locked_phone_is_an_error`); the switch is off by default and remembered (`old_file_loads`,
  `new_file_round_trips`).
- The row's four states and the renamed switch photographed from a test build in both looks (`SIDELIGHT_PREVIEW_WIFI`).

## Code map
- `crates/plume_utils/src/wifi.rs`: `Device::show_on_wifi`, `is_on`, and their tests.
- `apps/plumeimpactor/src/screen/wifi.rs`: `Wifi`, `check` (after Trust), the row (`view`), `preview`.
- `apps/plumeimpactor/src/screen/mod.rs`: `Message::Trust` starts the check, `Message::Wifi`, the `wifi` list.
- `apps/plumeimpactor/src/screen/settings.rs`: `this_device` (the row), `pairing_files` (the switch).
- `apps/plumeimpactor/src/remote/setup.rs`: `newer_pairing_files`, `send_pairing_file` (after an install).
- `crates/plume_store/src/store.rs`: `newer_pairing_files`, saved with the other settings.
