use crate::Error;
use base64::{Engine, engine::general_purpose};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;

use crate::auth::{
    Account, AuthenticationExtras, LoginState, PhoneNumber, TrustedPhoneNumber, VerifyBody,
    VerifyCode,
};

/// What came of asking Apple to text a code.
pub enum SmsSent {
    /// Sent, or already on its way: ask for it.
    Yes(VerifyBody),
    /// Not sent again, but the last code sent still works (Apple's -22979 and -22981): ask for it.
    UseLastCode(VerifyBody, String),
    /// Not sent: why, and the account's numbers if Apple listed them.
    No(String, Vec<TrustedPhoneNumber>),
}

/// A code check Apple refused because the sign-in itself has run out: start again.
fn expired(status: u16) -> Option<Error> {
    matches!(status, 401 | 403).then_some(Error::SignInExpired)
}

/// The JSON Apple sends back from its code requests (fields it leaves out stay empty).
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct CodeAnswer {
    service_errors: Vec<ServiceError>,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    trusted_phone_numbers: Vec<TrustedPhoneNumber>,
    trusted_phone_number: Option<TrustedPhoneNumber>,
    security_code: Option<SecurityCode>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ServiceError {
    code: String,
    title: String,
    message: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SecurityCode {
    too_many_codes_sent: bool,
    too_many_codes_validated: bool,
    security_code_locked: bool,
    security_code_cooldown: bool,
}

impl ServiceError {
    fn text(&self) -> String {
        match (self.title.is_empty(), self.message.is_empty()) {
            (false, false) => format!("{} {}", self.title, self.message),
            (true, false) => self.message.clone(),
            _ => format!("Apple error {}", self.code),
        }
    }
}

/// Reads Apple's answer to a request for a text to phone `id`. Apple often answers 412 with the
/// open challenge even though it sent the text (iloader issues 319, 818, 1109).
fn sms_answer(status: u16, text: &str, body: VerifyBody) -> SmsSent {
    if (200..300).contains(&status) {
        return SmsSent::Yes(body);
    }
    let answer: CodeAnswer = serde_json::from_str(text).unwrap_or_default();
    if let Some(error) = answer.service_errors.first() {
        return match error.code.as_str() {
            "-22979" | "-22981" => SmsSent::UseLastCode(body, error.text()),
            _ => SmsSent::No(error.text(), answer.trusted_phone_numbers),
        };
    }
    let id = body.phone_number.id;
    match &answer.security_code {
        Some(code) if code.too_many_codes_sent => SmsSent::UseLastCode(
            body,
            "Apple won't send more codes for now. Type the last code you received.".into(),
        ),
        Some(code)
            if code.too_many_codes_validated
                || code.security_code_locked
                || code.security_code_cooldown =>
        {
            SmsSent::No(
                "Apple has paused codes for this account after too many tries. Wait a while, then try again.".into(),
                answer.trusted_phone_numbers,
            )
        }
        Some(_) if status == 412 && answer.mode == "sms" && answer.kind == "verification" => {
            let listed = |id| answer.trusted_phone_numbers.iter().any(|p| p.id == id);
            if !answer.trusted_phone_numbers.is_empty() && !listed(id) {
                return SmsSent::No(
                    "Apple can't text that number. Choose another.".into(),
                    answer.trusted_phone_numbers,
                );
            }
            // The code goes to the phone Apple's open challenge names
            let mut body = body;
            if let Some(phone) = answer.trusted_phone_number.filter(|p| listed(p.id)) {
                body.phone_number.id = phone.id;
            }
            SmsSent::Yes(body)
        }
        _ => SmsSent::No(
            format!("Apple didn't send the text (HTTP {status})."),
            answer.trusted_phone_numbers,
        ),
    }
}

/// The digits of a typed or pasted code ("123 456" is shown on Apple devices), full-width ones too.
fn digits(code: &str) -> Result<String, Error> {
    let code: String = code
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32),
            _ => None,
        })
        .collect();
    if code.is_empty() {
        return Err(Error::TwoFactor("Type the code Apple sent.".into()));
    }
    Ok(code)
}

impl Account {
    pub async fn send_2fa_to_devices(&self) -> Result<LoginState, Error> {
        let headers = self.build_2fa_headers(false).await?;

        let res = self
            .client
            .get("https://gsa.apple.com/auth/verify/trusteddevice")
            .headers(headers)
            .send()
            .await?;

        let status_code = res.status();

        if !status_code.is_success() {
            return Err(Error::TwoFactor(format!(
                "Apple couldn't send the code to your devices (HTTP {}).",
                status_code.as_u16()
            )));
        }

        Ok(LoginState::Needs2FAVerification)
    }

    pub async fn send_sms_2fa_to_devices(&self, phone_id: u32) -> Result<SmsSent, Error> {
        let headers = self.build_2fa_headers(true).await?;

        let body = VerifyBody {
            phone_number: PhoneNumber { id: phone_id },
            mode: "sms".to_string(),
            security_code: None,
        };

        let res = self
            .client
            .put("https://gsa.apple.com/auth/verify/phone")
            .headers(headers)
            .json(&body)
            .send()
            .await?;

        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        Ok(sms_answer(status, &text, body))
    }

    pub async fn get_auth_extras(&self) -> Result<AuthenticationExtras, Error> {
        let headers = self.build_2fa_headers(true).await?;

        // Apple answers 201 here as a matter of course
        Ok(self
            .client
            .get("https://gsa.apple.com/auth")
            .headers(headers)
            .header("Accept", "application/json")
            .send()
            .await?
            .json::<AuthenticationExtras>()
            .await?)
    }

    pub async fn verify_2fa(&self, code: String) -> Result<LoginState, Error> {
        let code = digits(&code)?;
        let headers = self.build_2fa_headers(false).await?;
        let res = self
            .client
            .get("https://gsa.apple.com/grandslam/GsService2/validate")
            .headers(headers)
            .header(HeaderName::from_static("security-code"), HeaderValue::from_str(&code).map_err(|_| Error::Parse)?)
            .send()
            .await?;

        let status = res.status().as_u16();
        if let Some(e) = expired(status) {
            return Err(e);
        }
        let res: plist::Dictionary = plist::from_bytes(res.text().await?.as_bytes()).map_err(|_| {
            Error::TwoFactor(format!("Apple gave no answer to the code (HTTP {status})."))
        })?;
        if !(200..300).contains(&status) && res.get("Status").is_none() && res.get("ec").is_none() {
            return Err(Error::TwoFactor(format!("Apple didn't accept the code (HTTP {status}).")));
        }

        super::check_error(&res).map_err(|e| match e {
            Error::AuthSrpWithMessage(_, message) => Error::TwoFactor(message),
            e => e,
        })?;

        Ok(LoginState::NeedsLogin)
    }

    pub async fn verify_sms_2fa(
        &self,
        code: String,
        mut body: VerifyBody,
    ) -> Result<LoginState, Error> {
        let headers = self.build_2fa_headers(true).await?;
        body.security_code = Some(VerifyCode { code: digits(&code)? });
        let res = self
            .client
            .post("https://gsa.apple.com/auth/verify/phone/securitycode")
            .headers(headers)
            .json(&body)
            .send()
            .await?;

        let status = res.status();
        if let Some(e) = expired(status.as_u16()) {
            return Err(e);
        }
        if !status.is_success() {
            let answer: CodeAnswer =
                serde_json::from_str(&res.text().await.unwrap_or_default()).unwrap_or_default();
            return Err(Error::TwoFactor(match answer.service_errors.first() {
                Some(error) => error.text(),
                None => format!("Apple didn't accept the code (HTTP {}).", status.as_u16()),
            }));
        }

        Ok(LoginState::NeedsLogin)
    }

    async fn build_2fa_headers(&self, sms: bool) -> Result<HeaderMap, Error> {
        let spd = self.spd.as_ref().ok_or(Error::Parse)?;
        let text = |key| spd.get(key).and_then(plist::Value::as_string).ok_or(Error::Parse);
        let identity_token =
            general_purpose::STANDARD.encode(format!("{}:{}", text("adsid")?, text("GsIdmsToken")?));
        let value = |v: &str| HeaderValue::from_str(v).map_err(|_| Error::Parse);

        let mut headers = HeaderMap::new();
        let valid_anisette = self.get_anisette().await?;
        for (k, v) in valid_anisette.generate_headers(false, true, true) {
            headers.insert(HeaderName::from_bytes(k.as_bytes()).map_err(|_| Error::Parse)?, value(&v)?);
        }
        let kind = if sms { "application/json" } else { "text/x-xml-plist" };
        headers.insert("Content-Type", HeaderValue::from_static(kind));
        headers.insert("Accept", HeaderValue::from_static(kind));
        headers.insert("User-Agent", value(&valid_anisette.user_agent)?);
        headers.insert("Accept-Language", HeaderValue::from_static("en-us"));
        headers.append("X-Apple-Identity-Token", value(&identity_token)?);

        if let Ok(locale) = valid_anisette.get_header("x-apple-locale") {
            headers.insert("Loc", value(&locale)?);
        }

        Ok(headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(id: u32) -> VerifyBody {
        VerifyBody {
            phone_number: PhoneNumber { id },
            mode: "sms".into(),
            security_code: None,
        }
    }

    // Apple's 412 after sending the text (as in iloader issue 818, number made up)
    const OPEN: &str = r#"{"success":0,"trustedPhoneNumbers":[{"numberWithDialCode":"+1 (•••) •••-••00","nonFTEU":true,"obfuscatedNumber":"(•••) •••-••00","lastTwoDigits":"00","pushMode":"sms","id":3}],"phoneNumber":{"nonFTEU":false},"securityCode":{"length":6,"tooManyCodesSent":false,"tooManyCodesValidated":false,"securityCodeLocked":false,"securityCodeCooldown":false},"mode":"sms","type":"verification","authenticationType":"hsa2","trustedPhoneNumber":{"lastTwoDigits":"00","pushMode":"sms","id":3}}"#;

    #[test]
    fn sms_answers() {
        assert!(matches!(sms_answer(200, "", body(1)), SmsSent::Yes(_)));
        assert!(matches!(sms_answer(412, OPEN, body(3)), SmsSent::Yes(_)));
        match sms_answer(412, OPEN, body(1)) {
            SmsSent::No(_, phones) => assert_eq!(phones[0].id, 3),
            _ => panic!("a number Apple doesn't list must not count as sent"),
        }
        // Apple's open challenge is for another of the account's phones: the code is for that one
        let two = OPEN.replace(r#""id":3}],"#, r#""id":3},{"lastTwoDigits":"11","id":2}],"#);
        match sms_answer(412, &two, body(2)) {
            SmsSent::Yes(sent) => assert_eq!(sent.phone_number.id, 3),
            _ => panic!("an open challenge counts as sent"),
        }
        let locked = OPEN.replace("\"securityCodeLocked\":false", "\"securityCodeLocked\":true");
        assert!(matches!(sms_answer(412, &locked, body(3)), SmsSent::No(..)));
        let too_many = r#"{"serviceErrors":[{"code":"-22979","title":"Too many verification codes have been sent.","message":"Enter the last code you received or try again later."}]}"#;
        assert!(matches!(sms_answer(423, too_many, body(3)), SmsSent::UseLastCode(..)));
        let cant = r#"{"serviceErrors":[{"code":"-28248","message":"Verification codes can't be sent to this phone number at this time."}]}"#;
        assert!(matches!(sms_answer(400, cant, body(3)), SmsSent::No(..)));
        assert!(matches!(sms_answer(503, "<html>", body(3)), SmsSent::No(..)));
    }

    #[test]
    fn codes() {
        assert_eq!(digits(" 123 456\n").unwrap(), "123456");
        assert_eq!(digits("123-456").unwrap(), "123456");
        assert_eq!(digits("１２３ ４５６").unwrap(), "123456");
        assert!(digits("  ").is_err());
        assert!(expired(401).is_some() && expired(400).is_none());
    }
}
