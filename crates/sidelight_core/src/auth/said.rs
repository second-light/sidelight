//! What the sign-in tells the person at its code step. Written here in English (sidelight-cli, the logs); the app shows
//! each in the person's own language.
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// Apple's own words, as it gave them
    Apple(String),
    /// Apple refused with a code and no words
    AppleCode(String),
    TypeTheCode,
    NoMoreCodes,
    CodesPaused,
    CantTextNumber,
    TextNotSent(u16),
    NotSentToDevices(u16),
    NoAnswer(u16),
    NotAccepted(u16),
    KeepsAsking,
    NewAnisette,
    AskedAgain,
    /// The code didn't reach the devices, but a text can
    UseSms(Box<Said>),
    /// Anything else, such as a dropped connection, in its own technical words
    Other(String),
}

impl Said {
    /// The code step's words for an error: its own, or the error's technical words.
    pub fn of(e: &crate::Error) -> Said {
        match e {
            crate::Error::TwoFactor(said) => said.clone(),
            e => Said::Other(e.to_string()),
        }
    }
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Said::Apple(words) | Said::Other(words) => f.write_str(words),
            Said::AppleCode(code) => write!(f, "Apple error {code}"),
            Said::TypeTheCode => f.write_str("Type the code Apple sent."),
            Said::NoMoreCodes => f.write_str("Apple won't send more codes for now. Type the last code you received."),
            Said::CodesPaused => f.write_str(
                "Apple has paused codes for this account after too many tries. Wait a while, then try again.",
            ),
            Said::CantTextNumber => f.write_str("Apple can't text that number. Choose another."),
            Said::TextNotSent(status) => write!(f, "Apple didn't send the text (HTTP {status})."),
            Said::NotSentToDevices(status) => write!(f, "Apple couldn't send the code to your devices (HTTP {status})."),
            Said::NoAnswer(status) => write!(f, "Apple gave no answer to the code (HTTP {status})."),
            Said::NotAccepted(status) => write!(f, "Apple didn't accept the code (HTTP {status})."),
            Said::KeepsAsking => f.write_str(
                "Apple accepted the code but keeps asking for a new one, so it isn't recognising this computer, even \
                 with new Anisette data. Try again later.",
            ),
            Said::NewAnisette => f.write_str(
                "Apple didn't recognise this computer, so Sidelight gave it new Anisette data. Type the new code \
                 Apple sends.",
            ),
            Said::AskedAgain => f.write_str("Apple accepted the code but asked for a new one. Type the next code it sends."),
            Said::UseSms(why) => write!(f, "{why} Use Send via SMS instead."),
        }
    }
}
