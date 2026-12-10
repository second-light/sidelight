# Apple ID sign-in

Sidelight signs in to Apple the way a Mac's own sign-in service does, helped by an anisette server that supplies the
machine data Apple expects from a real Apple computer. From October 2026, sign-in on 2.7.2 and 2.7.3 broke at the
verification-code step: Apple refused the old Mac the anisette server describes, so the code never arrived or the code
box kept coming back, and accounts that only get codes by text message could not sign in at all. This version presents
a current Mac instead. It also reworks the code step: a wrong, mistyped or late code asks again with Apple's reason
instead of ending the sign-in, text-message requests are read the way Apple actually answers them, and the sign-in can
no longer quit the app without a word or sit on "Logging in..." for ever.

The problem is tracked on the original project as
[claration/impactor#305](https://github.com/claration/impactor/issues/305).

## Using it

1. In Settings, press Add Account.
2. Type the Apple ID's email and password and press Next. The button reads "Logging in..." while Apple answers.
3. If Apple asks for a code, the Two-Factor Authentication screen opens: "Enter the verification code sent to your
   device:". Type the code and press Verify. Spaces and dashes don't matter, so "123 456" as shown on an iPhone works,
   and so does a pasted code.
4. If no code arrives, "Didn't get a code?" lists a "Send via SMS" button for each trusted number Apple gives (with its
   last two digits). After one is pressed the screen reads "Enter the verification code sent to your phone:".
5. If Apple refuses a code or a text, its reason appears in red under the code box. Type the code again, or ask for a
   text to another number. The sign-in carries on; there is no need to start again.
6. If the sign-in cannot go on (see "The code step" below), the window goes back to the first screen with the
   reason in red. Type the password again and press Next to start a new one.

If Apple accepts a second code and still asks for a new one, it is not recognising this computer. Sidelight then gives
the computer new anisette data by itself and asks for one more code: "Apple didn't recognise this computer, so Sidelight
gave it new Anisette data. Type the new code Apple sends." Only if that fails too does the sign-in end, with "Apple
accepted the code but keeps asking for a new one, so it isn't recognising this computer, even with new Anisette data.
Try again later." Reset Anisette Data in Settings, under Troubleshooting, stays as a last resort.

The command-line tool signs in the same way:

```
sidelight-cli account login -u name@example.com
```

It prints Apple's reason before each repeated prompt. At the code prompt, typing `sms` asks for a text (with a choice of
number when the account has several), and ending the input (Ctrl-D) cancels the sign-in.

## How it works

### The Mac Apple sees

Apple's sign-in service (GrandSlam, `gsa.apple.com`) expects each request to carry anisette data (one-time machine
data made by Apple's own code) and an `X-MMe-Client-Info` line naming the computer's model, its system and the program
signing in. Sidelight gets anisette data from a remote server over SideStore's anisette v3 protocol
(`3rdparty/omnisette/src/remote_anisette_v3.rs`). The server also reports the Mac it emulates (`/v3/client_info`),
and 2.7.3 passed that line straight to Apple.

The default server, `mac-ani.jkcoxson.com`, still reports `<MacBookPro13,3> <Mac OS X;10.12.6;16G29>` (December
2026), an old MacBook Pro on macOS 10.12.6. From October 2026 Apple answers HTTP 403 to that Mac on the code
endpoints (`gsa.apple.com/auth*`). The password step still passes, which is why the failure showed only at the code.

`AnisetteClient::new` now checks the reported line with `is_refused_mac`: a system written `macOS` (any version) or
`Mac OS X` older than 11 is replaced by a current Mac, defined in `3rdparty/omnisette/src/lib.rs`:

```
X-MMe-Client-Info: <MacBookPro17,1> <Mac OS X;27.2.1;26B131> <com.apple.AuthKit/1 (com.apple.akd/1.0)>
User-Agent:        akd/1.0 CFNetwork/3896.200.61 Darwin/27.2.0
```

This is the identity iloader moved to in nab138/iloader@f4a605d. The same identity and user agent are used when the
anisette server sets the computer up with Apple (`provision_steps`), so the machine Apple registers is the same Mac
that signs in. The address lookup before that set-up (`GsService2/lookup`) keeps its own fixed line,
`LOOKUP_CLIENT_INFO` in `adi_proxy.rs` (`macOS;13.1`, from 2.7.0), which Apple still accepted in December 2026.

The system has to be written `Mac OS X`. Apple's first password step (SRP init at `gsa.apple.com/grandslam/GsService2`)
answers every `macOS` line tried with a 503 web page, whatever the version. Measured in December 2026 with a made-up
account, the `mac-ani.jkcoxson.com` server and the user agent above:

| `X-MMe-Client-Info` | SRP init |
|---|---|
| `<MacBookPro13,2> <macOS;13.1;22C65>` | 503 |
| `<MacBookPro18,3> <macOS;26.6;25F84>` | 503 |
| `<MacBookPro17,1> <macOS;27.2.1;26B131>` | 503 |
| `<MacBookPro17,1> <Mac OS X;26.6;25F84>` | 200, -20970 |
| `<MacBookPro17,1> <Mac OS X;27.2.1;26B131>` | 200, -20970 |
| `<MacBookPro13,3> <Mac OS X;10.12.6;16G29>` | 200, -20970 |

-20970 is "Your account information was entered incorrectly": Apple accepted the request and judged the made-up
account. The old Mac gets through this step too and only fails later, at the code endpoints.

The user agent now travels with the anisette data. `AnisetteData::with_route`
(`crates/sidelight_core/src/auth/anisette_data.rs`) takes it out of the provider's headers into
`AnisetteData::user_agent`, and it goes on the password step (`login.rs`), the app token (`token.rs`) and every code
request (`code_headers` in `two_factor_auth.rs`). In 2.7.3 those sent hard-coded strings:
`akd/1.0 CFNetwork/978.0.7 Darwin/18.7.0` for the first two and `Xcode` for the codes. The old `akd` string remains
only as the fallback for a provider that gives no user agent.

Sidelight's own sign-in now always passes an identity from its list of routes (`crates/sidelight_core/src/routes.rs`, see
[apple-changes.md](apple-changes.md)), and the built-in identity there is this same Mac. So whatever Mac a server
reports is no longer used, and `is_refused_mac` stays as the safeguard for any caller of omnisette that passes no
identity. A computer set up under the old identity needs no reset: its saved anisette state keeps working.

### The code step

The whole sign-in is one loop in `Account::login_with_anisette` (`crates/sidelight_core/src/auth/account/login.rs`). Each
time it needs a code it calls the caller's prompt with a `TwoFactorRequest`: the method (`Device` or `Sms`), the trusted
phone numbers, and `error`, the reason the code is asked for again. The app shows `error` in red on the code screen
(`RequestTwoFactor` in `login_window.rs`); sidelight-cli prints it as a warning.

| What happens | What Sidelight does |
|---|---|
| Apple refuses a code, the code is mistyped or late, or the connection drops | asks again with Apple's reason, up to eight times; the ninth refusal ends the sign-in |
| Apple answers -20209 (the Apple ID is locked) | ends at once, without asking again or trying another route: "Apple has locked this Apple ID after too many sign-in attempts. ..." (`Error::account_locked`, `code_refused` in `two_factor_auth.rs`); the same at the password step |
| Apple can't push the code to the account's devices | shows the code box with "Use Send via SMS instead." if Apple lists phone numbers; ends the sign-in if it lists none |
| A code check answers HTTP 401 or 403 | ends: "The sign-in has expired. Sign in again for a new code." (`Error::SignInExpired`) |
| Apple accepts a code but asks for a new one | asks again: "Apple accepted the code but asked for a new one. Type the next code it sends." |
| The same happens after a second accepted code | resets that route's anisette data once (below) and asks for a new code: more codes alone won't change Apple's view of the computer |
| It happens again after that reset | ends: "... even with new Anisette data. Try again later." |
| The user presses Cancel | ends |

In 2.7.3 any error ended the sign-in behind the code screen, which stayed up with nothing listening: Verify said
"Verifying..." for ever and Send via SMS did nothing. Now `LoginFailed` always returns the window to the first screen,
where Next starts a new sign-in.

### Anisette data reset by itself
Some of Apple's answers mean the computer's anisette data (the machine identity a sign-in presents, one per route:
[apple-changes.md](apple-changes.md)) has gone bad, and only a new identity fixes them. Sidelight makes one by itself, at
most once in a sign-in, when:

- Apple answers the password step with -22410, "This action could not be completed. Try again." (reports from other
  sideloading tools: Reset Anisette fixed it), or -45061, the identity not set up with Apple;
- Apple accepts a second code and still asks for a new one.

Only the route in use loses its identity (`routes::forget`): its `state.plist`, in the data folder for the original
route or in `anisette/<server>/<Mac>/` for any other. A new one is made through the same route, the password step runs
again, and Apple usually asks for a code, as for a new computer. The result log gets an `anisette reset` line with
the reason. If Apple answers the same way after the reset, the sign-in ends with Apple's words and a note that the reset
was already done. Signing in is the only time it happens: Auto Refresh and refresh from anywhere never reset anything.
Settings' Reset Anisette Data still resets every route.

The identity belongs to the computer, not to one Apple ID: other Apple IDs saved in Sidelight use the same one, so
after a reset they may be asked to sign in again (Auto Refresh says so for an app on that account), as after the
button.

### Text messages

`send_sms_2fa_to_devices` asks Apple to text a code, and `sms_answer` (`two_factor_auth.rs`) reads the answer:

| Apple's answer | Read as |
|---|---|
| HTTP 2xx | sent |
| HTTP 412 with Apple's open SMS challenge | sent; the code is checked against the phone the open challenge names |
| The same, when Apple lists numbers and the one asked for isn't among them | not sent: "Apple can't text that number. Choose another." |
| Error -22979 or -22981, or `tooManyCodesSent` | not sent again, but the last code still works: the SMS code box opens with Apple's message |
| `securityCodeLocked`, `securityCodeCooldown` or `tooManyCodesValidated` | not sent: "Apple has paused codes for this account after too many tries." |
| Any other error, such as -28248 | not sent, with Apple's own message |
| Anything else, a web page included | not sent: "Apple didn't send the text (HTTP n)." |

When a text is not sent, the code box Sidelight came from opens again with the reason, and with Apple's list of numbers
if the answer carried one.

Apple often answers 412 with the open challenge even though it has sent the text (the same is reported in iloader
issues 319, 818 and 1109). 2.7.3 treated any non-2xx answer as a failure, so the text arrived while Impactor said
"Failed to send SMS 2FA". It also ended the sign-in on -22979 ("Too many verification codes have been sent"), and
signing in again asked for yet another code, which is the loop many users met.

Accounts that only receive codes by text get Apple's `secondaryAuth` answer. Sidelight texts the first listed number at
once; if Apple doesn't send, the SMS code box opens with the reason and the number buttons.

Smaller fixes on the same path:
- `TrustedPhoneNumber` fields may be missing. 2.7.3 read the list all or nothing, so one odd entry hid every Send via
  SMS button.
- `GET /auth` answers 201 as a matter of course. 2.7.3 took 201 to mean a text had been sent, and read the first phone
  number without checking there was one.
- `digits` sends only the code's digits, full-width ones converted, so "123 456", "123-456" and "１２３ ４５６" all
  send `123456`. 2.7.3 sent the space with the code, and Apple refused it.

### No silent quits

Release builds stop the whole app on any panic (`panic = "abort"` in `Cargo.toml`), with no message. 2.7.3's sign-in
called `unwrap` or `panic!` on data from outside the app in many places: the anisette server's answers, Apple's
provisioning answers, `check_error` and `parse_response`, the SRP values, `decrypt_cbc`, the app token, the account
name, header values built from Apple's data, and a saved `state.plist`. Each now returns an error that the window
shows.

One of them is easy to meet: anisette data is fetched again when it is over a minute old, and in 2.7.3 a failed fetch
at that point panicked. So a sign-in that spent more than a minute on the code screen quit the app if the anisette
server had a hiccup just then. Now `AnisetteData::current` refreshes the data for both the account and the developer
service, and a failure is an ordinary error. A `state.plist` whose identifier is damaged reads as no state, so the
computer is set up afresh. A clock that has gone backwards counts as data that needs refreshing.

### No endless "Logging in..."

2.7.3's anisette set-up loop skipped empty reads with `continue`, so once the server closed the connection the loop
spun for ever, and no request had a time limit. Now a closed connection is an error ("The anisette server hung up
during setup"), and every request has limits:

| Requests | Connect | In all |
|---|---|---|
| Apple's sign-in, codes and developer service (`sidelight_core::client`) | 30 s | 120 s each |
| The anisette server, and Apple's provisioning addresses during set-up (`make_reqwest`) | 20 s | 60 s each |
| The anisette set-up as a whole (`AnisetteClient::provision`) | | 60 s |

### The password scheme

Apple chooses how the password enters the SRP exchange and names it in its first answer (`sp`). With `s2k` the
password's SHA-256 hash goes into PBKDF2 as bytes; with `s2k_fo` it goes in as hex text. 2.7.3 offered both schemes but
always used the bytes, so for an account Apple puts on `s2k_fo` the proof was wrong and Apple answered "incorrect
password" to the right password. `password_step` now follows `sp`, as pyicloud and isideload do. Sidelight accepts
Apple's round count only between 1 and 1,000,000.

## Limits and known issues

- The current-Mac identity is fixed in the code. When Apple refuses it, a new identity is needed, either added to
  `sign-in-routes.json` or in a new version ([apple-changes.md](apple-changes.md)).
- Accounts protected by security keys can't sign in.
- Apple's `hsc 434` (a request to resync the anisette data) is not handled; Reset Anisette Data is the way out.
- If Apple refuses the push to the account's devices and lists no phone numbers, the sign-in ends.
- The `s2k_fo` handling matches other clients (pyicloud, isideload) but has not been confirmed with an account Apple
  puts on that scheme.
- The local anisette provider (`adi_proxy.rs`, `store_services_core.rs`) still unwraps Apple's answers. It runs only
  when Apple's Android library has been placed in the data folder by hand.

## How it was tested

- Unit tests, `cargo test -p sidelight_core`: `sms_answers` (a 412 with an open challenge for the listed number and for
  another of the account's numbers, a number Apple doesn't list, a locked code, -22979, -28248, a 503 web page) and
  `codes` (spaces, dashes, full-width digits, an empty code, 401 as an expired sign-in), both in `two_factor_auth.rs`.
- Apple's first password step with a made-up account, for each identity line in the table above (December 2026).
- Real sign-ins with the identity fix on 2.7.3: on macOS (Apple silicon) the trusted-device code arrived within
  seconds and the teams loaded; on macOS again after Reset Anisette Data, so that Apple asked for a code, Send via SMS
  brought the text almost at once and the code was accepted; on Windows 11 the teams loaded without a code, through a
  computer set up under the old identity.
- A real sign-in on macOS with every change on this page, after Apple had expired the saved session.

## Code map

- `3rdparty/omnisette/src/lib.rs`: `CURRENT_MAC_CLIENT_INFO`, `CURRENT_MAC_USER_AGENT`, `set_client_identity`.
- `3rdparty/omnisette/src/remote_anisette_v3.rs`: `is_refused_mac`, `AnisetteClient::new`, `get_headers`,
  `provision` and `provision_steps`, the anisette server's time limits.
- `crates/sidelight_core/src/auth/anisette_data.rs`: `AnisetteData` with its user agent and route, `current`,
  `first_answering`.
- `crates/sidelight_core/src/auth/account/login.rs`: `login`, `login_with_anisette` (the code loop), `STALE_ANISETTE` and
  `fresh_anisette` (the reset by itself), `text_code`,
  `login_email_pass` and `password_step` (the password step, `s2k_fo`).
- `crates/sidelight_core/src/auth/account/two_factor_auth.rs`: `SmsSent`, `sms_answer`, `digits`, `expired`,
  `verify_2fa`, `verify_sms_2fa`, `code_headers`, tests.
- `crates/sidelight_core/src/auth/account/token.rs`: the app token, with the identity's user agent.
- `crates/sidelight_core/src/auth/mod.rs`: `TwoFactorRequest`, `TrustedPhoneNumber`.
- `crates/sidelight_core/src/auth/said.rs`: `Said`, every sentence the code step shows, in English for sidelight-cli and the log.
- `crates/sidelight_core/src/lib.rs`: `Error::TwoFactor`, `Error::SignInExpired`, `Error::SignInRefused`,
  `Error::StillRefused`, `client()`.
- `apps/sidelight/src/screen/plain_error.rs`: `said` and `sign_in_error`, the same sentences in the app's language
  (the `login_*` lines of `locales/`; a test checks the English matches `said.rs` word for word).
- `apps/sidelight/src/screen/windows/login_window.rs`: the sign-in window, `RequestTwoFactor`, `LoginFailed`;
  `BodySized` makes the window taller while a long message needs it, so Cancel and Next always stay in view.
- `apps/sidelight-cli/src/commands/account.rs`: `sidelight-cli account login`.
