use omnisette::AnisetteConfiguration;
use plist::{Dictionary, Value};
use reqwest::header::{HeaderMap, HeaderValue};
use sha2::{Digest, Sha256};
use srp::groups::G2048;

use crate::{Error, results, routes};

use crate::auth::account::two_factor_auth::SmsSent;
use crate::auth::account::{check_error, parse_response};
use crate::auth::anisette_data::AnisetteData;
use crate::auth::{
    Account, ChallengeRequest, ChallengeRequestBody, GSA_ENDPOINT, InitRequest, InitRequestBody,
    LoginState, PhoneNumber, RequestHeader, TrustedPhoneNumber, TwoFactorAction, TwoFactorMethod,
    TwoFactorRequest, VerifyBody,
};

/// Apple's answers at the password step that mean stale Anisette data: -22410 ("could not be completed"), -45061.
const STALE_ANISETTE: [i64; 2] = [-22410, -45061];

impl Account {
    pub async fn login(
        appleid_closure: impl Fn() -> Result<(String, String), String>,
        tfa_closure: impl Fn(TwoFactorRequest) -> Result<TwoFactorAction, String>,
        config: AnisetteConfiguration,
    ) -> Result<Account, Error> {
        let anisette = AnisetteData::first_answering(&config, None).await?;
        let account = Account::login_with_anisette(appleid_closure, tfa_closure, anisette).await;
        let outcome = account.as_ref().map_or_else(results::outcome, |_| "ok".into());
        results::record(config.configuration_path(), "sign-in", None, &outcome);
        account
    }

    pub async fn login_with_anisette<
        F: Fn() -> Result<(String, String), String>,
        G: Fn(TwoFactorRequest) -> Result<TwoFactorAction, String>,
    >(
        appleid_closure: F,
        tfa_closure: G,
        anisette: AnisetteData,
    ) -> Result<Account, Error> {
        let mut _self = Account::new_with_anisette(anisette)?;
        let (username, password) = appleid_closure().map_err(|e| {
            Error::AuthSrpWithMessage(0, format!("Failed to get Apple ID credentials: {}", e))
        })?;

        let mut reset = false;
        // A refused first step moves on to the next route (kept once the teams load: DeveloperSession::keep_route)
        let mut response = loop {
            match _self.login_email_pass(&username, &password).await {
                Err(Error::SignInRefused(why)) => {
                    let tried = _self.anisette.lock().await.clone();
                    match AnisetteData::first_answering(&tried.config, Some(&tried.route)).await {
                        Ok(next) => _self = Account::new_with_anisette(next)?,
                        Err(_) => return Err(Error::SignInRefused(why)),
                    }
                }
                Err(Error::AuthSrpWithMessage(code, em)) if STALE_ANISETTE.contains(&code) => {
                    if reset {
                        let em = format!("{em} Sidelight has already reset this computer's Anisette data; try again later.");
                        return Err(Error::AuthSrpWithMessage(code, em));
                    }
                    reset = true;
                    _self = _self.fresh_anisette(&format!("apple {code}")).await?;
                }
                result => break result?,
            }
        };
        // Fetched the first time 2FA is needed, so the caller can offer an SMS fallback.
        let mut phones: Vec<TrustedPhoneNumber> = Vec::new();
        // Shown with the next code prompt: why it's asked again. A refused or mistyped code
        // keeps the sign-in going, so the user never has to start again (and get a new code).
        let mut notice: Option<String> = None;
        let mut accepted = 0;
        let mut refused = 0;
        // A refused code or a dropped connection asks again; anything else (an expired sign-in)
        // ends it, and so does the ninth refusal.
        let mut again = |e: Error, notice: &mut Option<String>| match e {
            Error::TwoFactor(_) | Error::Reqwest(_) if refused < 8 => {
                refused += 1;
                *notice = Some(e.to_string());
                Ok(())
            }
            e => Err(e),
        };

        loop {
            if matches!(
                response,
                LoginState::Needs2FAVerification | LoginState::NeedsSMS2FAVerification(_)
            ) && phones.is_empty()
            {
                if let Ok(extras) = _self.get_auth_extras().await {
                    phones = extras.trusted_phone_numbers;
                }
            }
            let ask = |method, notice: &mut Option<String>| {
                tfa_closure(TwoFactorRequest {
                    method,
                    trusted_phone_numbers: phones.clone(),
                    error: notice.take(),
                })
                .map_err(|e| Error::AuthSrpWithMessage(0, format!("Failed to get 2FA code: {}", e)))
            };
            response = match response {
                LoginState::NeedsDevice2FA => match _self.send_2fa_to_devices().await {
                    Ok(state) => state,
                    // A text may still get through
                    Err(e) => {
                        if let Ok(extras) = _self.get_auth_extras().await {
                            phones = extras.trusted_phone_numbers;
                        }
                        if phones.is_empty() {
                            return Err(e);
                        }
                        notice = Some(format!("{e} Use Send via SMS instead."));
                        LoginState::Needs2FAVerification
                    }
                },
                LoginState::Needs2FAVerification => {
                    match ask(TwoFactorMethod::Device, &mut notice)? {
                        TwoFactorAction::SubmitCode(code) => match _self.verify_2fa(code).await {
                            Ok(state) => {
                                accepted += 1;
                                state
                            }
                            Err(e) => {
                                again(e, &mut notice)?;
                                LoginState::Needs2FAVerification
                            }
                        },
                        TwoFactorAction::SendSms(id) => {
                            _self
                                .text_code(id, &mut phones, &mut notice, LoginState::Needs2FAVerification)
                                .await
                        }
                    }
                }
                LoginState::NeedsSMS2FA => {
                    if phones.is_empty() {
                        if let Ok(extras) = _self.get_auth_extras().await {
                            phones = extras.trusted_phone_numbers;
                        }
                    }
                    let id = phones.first().map(|p| p.id).unwrap_or(1);
                    let retry = LoginState::NeedsSMS2FAVerification(VerifyBody {
                        phone_number: PhoneNumber { id },
                        mode: "sms".into(),
                        security_code: None,
                    });
                    _self.text_code(id, &mut phones, &mut notice, retry).await
                }
                LoginState::NeedsSMS2FAVerification(body) => {
                    match ask(TwoFactorMethod::Sms, &mut notice)? {
                        TwoFactorAction::SubmitCode(code) => {
                            match _self.verify_sms_2fa(code, body.clone()).await {
                                Ok(state) => {
                                    accepted += 1;
                                    state
                                }
                                Err(e) => {
                                    again(e, &mut notice)?;
                                    LoginState::NeedsSMS2FAVerification(body)
                                }
                            }
                        }
                        TwoFactorAction::SendSms(id) => {
                            let retry = LoginState::NeedsSMS2FAVerification(body);
                            _self.text_code(id, &mut phones, &mut notice, retry).await
                        }
                    }
                }
                LoginState::NeedsLogin => {
                    let state = _self.login_email_pass(&username, &password).await?;
                    let asks_again =
                        !matches!(state, LoginState::LoggedIn | LoginState::NeedsExtraStep(_));
                    // Apple asking again after accepting codes means it doesn't recognise this
                    // computer; more codes won't change that, new Anisette data may.
                    if accepted >= 2 && asks_again {
                        if reset {
                            return Err(Error::TwoFactor(
                                "Apple accepted the code but keeps asking for a new one, so it isn't recognising this computer, even with new Anisette data. Try again later.".into(),
                            ));
                        }
                        reset = true;
                        accepted = 0;
                        _self = _self.fresh_anisette("asked again after 2 codes").await?;
                        notice = Some("Apple didn't recognise this computer, so Sidelight gave it new Anisette data. Type the new code Apple sends.".into());
                        _self.login_email_pass(&username, &password).await?
                    } else {
                        if asks_again {
                            notice = Some("Apple accepted the code but asked for a new one. Type the next code it sends.".into());
                        }
                        state
                    }
                }
                LoginState::LoggedIn => return Ok(_self),
                LoginState::NeedsExtraStep(step) => {
                    if _self.get_pet().is_some() {
                        return Ok(_self);
                    } else {
                        return Err(Error::ExtraStep(step));
                    }
                }
            };
        }
    }

    /// The automatic Reset Anisette Data, for this route only, recorded in the result log.
    async fn fresh_anisette(&self, why: &str) -> Result<Account, Error> {
        let tried = self.anisette.lock().await.clone();
        routes::forget(&tried.config, &tried.route);
        let dir = tried.config.configuration_path();
        results::record(dir, "anisette reset", Some(&tried.route), why);
        Account::new_with_anisette(AnisetteData::with_route(tried.config, tried.route).await?)
    }

    /// Asks Apple to text a code to phone `id`. If it doesn't, `retry` is asked for again with
    /// Apple's reason (and its list of numbers, if it gave one).
    async fn text_code(
        &self,
        id: u32,
        phones: &mut Vec<TrustedPhoneNumber>,
        notice: &mut Option<String>,
        retry: LoginState,
    ) -> LoginState {
        match self.send_sms_2fa_to_devices(id).await {
            Ok(SmsSent::Yes(body)) => LoginState::NeedsSMS2FAVerification(body),
            Ok(SmsSent::UseLastCode(body, why)) => {
                *notice = Some(why);
                LoginState::NeedsSMS2FAVerification(body)
            }
            Ok(SmsSent::No(why, numbers)) => {
                if !numbers.is_empty() {
                    *phones = numbers;
                }
                *notice = Some(why);
                retry
            }
            Err(e) => {
                *notice = Some(e.to_string());
                retry
            }
        }
    }

    /// The password step, its outcome added to the result log.
    pub async fn login_email_pass(
        &mut self,
        username: &str,
        password: &str,
    ) -> Result<LoginState, Error> {
        let result = self.email_pass(username, password).await;
        let outcome = match &result {
            Ok(LoginState::LoggedIn) => "signed in".into(),
            Ok(_) => "code needed".into(),
            Err(e) => results::outcome(e),
        };
        let anisette = self.anisette.lock().await;
        let dir = anisette.config.configuration_path();
        results::record(dir, "password step", Some(&anisette.route), &outcome);
        result
    }

    async fn email_pass(&mut self, username: &str, password: &str) -> Result<LoginState, Error> {
        let username_for_spd = username.to_string().to_lowercase();
        let srp_client = srp::Client::<G2048, Sha256>::new_with_options(false);
        let a: Vec<u8> = (0..32).map(|_| rand::random::<u8>()).collect();
        let a_pub = srp_client.compute_public_ephemeral(&a);

        let anisette = self.get_anisette().await?;

        let mut gsa_headers = HeaderMap::new();
        gsa_headers.insert(
            "Content-Type",
            HeaderValue::from_str("text/x-xml-plist").unwrap(),
        );
        gsa_headers.insert("Accept", HeaderValue::from_str("*/*").unwrap());
        let value = |v: &str| HeaderValue::from_str(v).map_err(|_| Error::Parse);
        gsa_headers.insert("User-Agent", value(&anisette.user_agent)?);
        gsa_headers.insert(
            "X-MMe-Client-Info",
            value(&anisette.get_header("x-mme-client-info")?)?,
        );

        let header = RequestHeader {
            version: "1.0.1".to_string(),
        };
        let init_body = InitRequestBody {
            a_pub: plist::Value::Data(a_pub),
            cpd: anisette.to_plist(true, false, false),
            operation: "init".to_string(),
            ps: vec!["s2k".to_string(), "s2k_fo".to_string()],
            username: username_for_spd.clone(),
        };

        let init_packet = InitRequest {
            header: header.clone(),
            request: init_body,
        };

        let mut buffer = Vec::new();
        plist::to_writer_xml(&mut buffer, &init_packet)?;

        let res = self
            .client
            .post(GSA_ENDPOINT)
            .headers(gsa_headers.clone())
            .body(buffer)
            .send()
            .await;

        // Turned away here, it's this computer Apple refuses, not the account: another route may get through
        let res = parse_response(res).await.map_err(|e| match e {
            Error::GeneralHttpError { status, .. } => Error::SignInRefused(format!("HTTP {status}")),
            Error::Parse | Error::Plist(_) => Error::SignInRefused("a web page".into()),
            e => e,
        })?;
        check_error(&res)?;

        let data = |key| res.get(key).and_then(Value::as_data).ok_or(Error::Parse);
        let (salt, b_pub) = (data("s")?, data("B")?);
        let iters = res.get("i").and_then(Value::as_signed_integer);
        let iters = iters.and_then(|i| u32::try_from(i).ok()).filter(|i| (1..=1_000_000).contains(i)).ok_or(Error::Parse)?;
        let c = res.get("c").and_then(Value::as_string).ok_or(Error::Parse)?;

        // Apple picks the scheme; "s2k_fo" takes the password's hash written in hex
        let hashed_password = Sha256::digest(password.as_bytes());
        let hashed_password = match res.get("sp").and_then(Value::as_string) {
            Some("s2k_fo") => hex::encode(hashed_password).into_bytes(),
            _ => hashed_password.to_vec(),
        };

        let mut password_buf = [0u8; 32];
        pbkdf2::pbkdf2::<hmac::Hmac<Sha256>>(
            &hashed_password,
            salt,
            iters,
            &mut password_buf,
        )?;

        let verifier = srp_client
            .process_reply(&a, username_for_spd.as_bytes(), &password_buf, salt, b_pub)
            .map_err(|_| Error::Parse)?;

        let challenge_body = ChallengeRequestBody {
            m: plist::Value::Data(verifier.proof().to_vec()),
            c: c.to_string(),
            cpd: anisette.to_plist(true, false, false),
            operation: "complete".to_string(),
            username: username_for_spd.clone(),
        };

        let challenge_packet = ChallengeRequest {
            header,
            request: challenge_body,
        };

        let mut buffer = Vec::new();
        plist::to_writer_xml(&mut buffer, &challenge_packet)?;

        gsa_headers.insert("Connection", HeaderValue::from_static("close"));

        let res = self
            .client
            .post(GSA_ENDPOINT)
            .headers(gsa_headers)
            .body(buffer)
            .send()
            .await;

        let res = parse_response(res).await?;
        check_error(&res)?;

        let data = |key| res.get(key).and_then(Value::as_data).ok_or(Error::Parse);
        verifier.verify_server(data("M2")?).map_err(|_| Error::Parse)?;

        let spd_decrypted = super::decrypt_cbc(&verifier, data("spd")?)?;
        let mut spd: Dictionary = plist::from_bytes(&spd_decrypted)?;

        if !spd.contains_key("appleId") {
            spd.insert(
                "appleId".to_string(),
                plist::Value::String(username_for_spd),
            );
        }

        self.spd = Some(spd);

        let status = res.get("Status").and_then(Value::as_dictionary).ok_or(Error::Parse)?;
        if let Some(Value::String(auth_type)) = status.get("au") {
            return match auth_type.as_str() {
                "trustedDeviceSecondaryAuth" => Ok(LoginState::NeedsDevice2FA),
                "secondaryAuth" => Ok(LoginState::NeedsSMS2FA),
                other => Ok(LoginState::NeedsExtraStep(other.to_string())),
            };
        }

        if status.get("hsc").and_then(|v| v.as_signed_integer()) == Some(409) {
            return Ok(LoginState::Needs2FAVerification);
        }

        Ok(LoginState::LoggedIn)
    }

    pub fn get_pet(&self) -> Option<String> {
        let token = self.spd.as_ref()?.get("t")?.as_dictionary()?;
        let pet = token.get("com.apple.gs.idms.pet")?.as_dictionary()?;
        Some(pet.get("token")?.as_string()?.to_string())
    }

    pub fn get_name(&self) -> (String, String) {
        let text = |key| {
            let value = self.spd.as_ref().and_then(|spd| spd.get(key));
            value.and_then(Value::as_string).unwrap_or_default().to_string()
        };
        (text("fn"), text("ln"))
    }

    pub async fn get_anisette(&self) -> Result<AnisetteData, Error> {
        AnisetteData::current(&self.anisette).await
    }
}
