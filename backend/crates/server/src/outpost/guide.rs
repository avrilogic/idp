//! Asks idp which hosts this outpost guards, and who may use them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::Result;
use idp_kit::Connection;
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use reqwest::{Certificate, StatusCode};
use serde_json::{Value, json};

use super::state::Told;

/// So long idp may let us wait for something new, in seconds.
pub const WAIT: u64 = 25;
/// Longer than that, with some time for the answer.
const PATIENCE: Duration = Duration::from_secs(35);
/// The internal name may have two addresses, and one of them may be dead: then
/// the other one gets its turn (FR-410).
const CONNECT: Duration = Duration::from_secs(4);
/// Bytes of an answer at most.
const MAX: usize = 16 << 20;

pub enum Answer {
    New(Told),
    /// There is nothing newer.
    Same,
    /// idp does not know this outpost any more.
    Unknown,
}

pub struct Guide {
    http: reqwest::Client,
    address: String,
    key: EncodingKey,
    public: Jwk,
}

pub fn clock() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs().try_into().unwrap_or(i64::MAX))
}

/// 32 random bytes as a text.
pub fn random() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// Why, with what caused it: reqwest alone says "error sending request".
fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut next = e.source();
    while let Some(e) = next {
        text = format!("{text}: {e}");
        next = e.source();
    }
    text
}

impl Guide {
    pub fn new(own: &Connection) -> Result<Guide> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("idp-outpost/", env!("CARGO_PKG_VERSION")))
            .timeout(PATIENCE)
            .connect_timeout(CONNECT)
            .redirect(reqwest::redirect::Policy::none());
        // idp's own CA and no other: nobody else can take its place (T46).
        let http = match &own.ca {
            None => http,
            Some(ca) => http.tls_certs_only(Certificate::from_pem_bundle(ca.as_bytes())?),
        };
        let key = EncodingKey::from_ec_der(&URL_SAFE_NO_PAD.decode(own.key.reveal())?);
        let mut public = Jwk::from_encoding_key(&key, Algorithm::ES256)?;
        // Nothing but the key itself.
        public.common = Default::default();
        Ok(Guide {
            http: http.build()?,
            address: format!("{}/outpost/hosts", own.address),
            key,
            public,
        })
    }

    /// Says that whoever sends this request holds the key (RFC 9449, 4.2).
    fn proof(&self) -> std::result::Result<String, String> {
        let mut header = Header::new(Algorithm::ES256);
        header.typ = Some("dpop+jwt".into());
        header.jwk = Some(self.public.clone());
        let claims = json!({
            "htm": "POST", "htu": self.address, "iat": clock(), "jti": random(),
        });
        jsonwebtoken::encode(&header, &claims, &self.key).map_err(|e| e.to_string())
    }

    /// Asks whether there is something newer than `have`, and waits for it up to
    /// `wait` seconds.
    pub async fn ask(
        &self,
        have: Option<(i64, i64)>,
        wait: u64,
    ) -> std::result::Result<Answer, String> {
        let mut question = json!({ "wait": wait, "software_version": crate::VERSION });
        if let Some((epoch, version)) = have {
            question["have"] = json!(format!("{epoch}.{version}"));
        }
        let request = self
            .http
            .post(&self.address)
            .header("DPoP", self.proof()?)
            .header("Content-Type", "application/json")
            .body(question.to_string());
        let mut answer = request.send().await.map_err(|e| chain(&e))?;
        let mut body = vec![];
        while let Some(part) = answer.chunk().await.map_err(|e| chain(&e))? {
            body.extend_from_slice(&part);
            if body.len() > MAX {
                return Err("the answer of idp is too long".into());
            }
        }
        match answer.status() {
            StatusCode::NO_CONTENT => Ok(Answer::Same),
            StatusCode::OK => match serde_json::from_slice(&body) {
                Ok(told) => Ok(Answer::New(told)),
                Err(e) => Err(format!("the answer of idp cannot be read: {e}")),
            },
            status => {
                let said: Value = serde_json::from_slice(&body).unwrap_or_default();
                let word = said["error"].as_str().unwrap_or_default();
                if status == StatusCode::UNAUTHORIZED && word == "invalid_token" {
                    return Ok(Answer::Unknown);
                }
                let word: String = word.chars().filter(|c| !c.is_control()).take(100).collect();
                let clock = match word.as_str() {
                    "invalid_dpop_proof" => "; is the clock of this machine right?",
                    _ => "",
                };
                Err(format!("idp says {} {word}{clock}", status.as_u16()))
            }
        }
    }
}
