//! Speaks OpenID Connect with upstreams: where they are, what they sign with,
//! and what they answer for a code. The rules about an answer are in the core.
//!
//! The crate `openidconnect` would bring a second set of cryptography; what is
//! needed of it are the three requests below.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::{Error, Kind, Result, async_trait, refusal};
use idp_core::upstream::{self, Claims, Question, Upstream};
use jsonwebtoken::jwk::JwkSet;
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::sign;

const PATIENCE: Duration = Duration::from_secs(5);
/// Bytes of one answer.
const MAX_ANSWER: usize = 256 * 1024;
/// How long addresses and keys of an upstream are kept.
const KEPT: Duration = Duration::from_secs(60 * 60);
/// They are fetched earlier for a key that is new, but not more often than this.
const FRESH: Duration = Duration::from_secs(60);

pub struct Client {
    http: reqwest::Client,
    plain_http: bool,
    kept: Mutex<HashMap<String, Known>>,
}

#[derive(Clone)]
struct Known {
    at: Instant,
    addresses: Addresses,
    keys: JwkSet,
}

/// What an issuer says about itself (OpenID Connect Discovery).
#[derive(Clone, Deserialize)]
struct Addresses {
    issuer: String,
    authorization_endpoint: Url,
    token_endpoint: Url,
    jwks_uri: Url,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
}

#[derive(Deserialize)]
struct IdToken {
    iss: String,
    sub: String,
    aud: sign::OneOrMany,
    azp: Option<String>,
    exp: i64,
    nonce: Option<String>,
    email: Option<String>,
    /// Some write "true".
    email_verified: Option<serde_json::Value>,
    hd: Option<String>,
    name: Option<String>,
}

/// The service is away or talks nonsense. The person can do nothing about it but
/// take another way; the log says what it was.
fn away(issuer: &str, why: &dyn std::fmt::Display) -> Error {
    tracing::warn!(issuer, why = %why, "an upstream does not answer as it should");
    refusal(
        Kind::Precondition,
        "this service does not answer at the moment; try again later or sign in another way",
    )
}

impl Client {
    pub fn new(plain_http: bool) -> Result<Client> {
        let http = reqwest::Client::builder()
            .user_agent("idp")
            .timeout(PATIENCE)
            .https_only(!plain_http)
            .no_proxy()
            // An address that was allowed does not lead to another one (T26).
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Client {
            http,
            plain_http,
            kept: Mutex::default(),
        })
    }

    /// Makes a call; the status, and the body if it is not too long.
    async fn call(
        &self,
        request: RequestBuilder,
    ) -> std::result::Result<(StatusCode, Vec<u8>), String> {
        let mut res = request.send().await.map_err(|e| e.to_string())?;
        let mut body = vec![];
        while let Some(part) = res.chunk().await.map_err(|e| e.to_string())? {
            body.extend_from_slice(&part);
            if body.len() > MAX_ANSWER {
                return Err("the answer is too long".into());
            }
        }
        Ok((res.status(), body))
    }

    async fn get<T: DeserializeOwned>(&self, address: Url) -> std::result::Result<T, String> {
        let (status, body) = self.call(self.http.get(address.clone())).await?;
        if status != StatusCode::OK {
            return Err(format!("{address} says {status}"));
        }
        serde_json::from_slice(&body).map_err(|e| format!("{address}: {e}"))
    }

    /// Its addresses and keys, not older than `most`.
    async fn known(&self, issuer: &str, most: Duration) -> Result<Known> {
        let kept = self
            .kept
            .lock()
            .expect("nobody panics here")
            .get(issuer)
            .cloned();
        if let Some(kept) = kept.filter(|k| k.at.elapsed() < most) {
            return Ok(kept);
        }
        let fetched = async {
            let about = format!("{issuer}/.well-known/openid-configuration");
            let about = about.parse().map_err(|e| format!("{e}"))?;
            let addresses: Addresses = self.get(about).await?;
            if addresses.issuer != issuer {
                return Err(format!("it calls itself {}", addresses.issuer));
            }
            let page = &addresses.authorization_endpoint;
            if page.scheme() != "https" && !self.plain_http {
                return Err(format!("{page} is not encrypted"));
            }
            let keys = self.get(addresses.jwks_uri.clone()).await?;
            Ok(Known {
                at: Instant::now(),
                addresses,
                keys,
            })
        };
        let known: Known = fetched.await.map_err(|why: String| away(issuer, &why))?;
        let mut all = self.kept.lock().expect("nobody panics here");
        all.insert(issuer.to_owned(), known.clone());
        Ok(known)
    }

    /// Reads an ID token if one of the issuer's keys signed it.
    async fn read(&self, issuer: &str, token: &str) -> Result<Option<IdToken>> {
        let Ok(header) = jsonwebtoken::decode_header(token) else {
            return Ok(None);
        };
        let Some(kid) = header.kid else {
            return Ok(None);
        };
        for most in [KEPT, FRESH] {
            let known = self.known(issuer, most).await?;
            if let Some(key) = known.keys.find(&kid) {
                return Ok(sign::read(token, key));
            }
        }
        Ok(None)
    }
}

#[async_trait]
impl upstream::Client for Client {
    async fn address(
        &self,
        u: &Upstream,
        back: &str,
        state: &str,
        question: &Question,
    ) -> Result<String> {
        let mut page = self
            .known(&u.issuer, KEPT)
            .await?
            .addresses
            .authorization_endpoint;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&question.verifier));
        page.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &u.client_id)
            .append_pair("redirect_uri", back)
            .append_pair("scope", "openid email profile")
            .append_pair("state", state)
            .append_pair("nonce", &question.nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            // Somebody with several accounts there chooses; nobody is signed in
            // here by surprise.
            .append_pair("prompt", "select_account");
        Ok(page.into())
    }

    async fn claims(
        &self,
        u: &Upstream,
        back: &str,
        question: &Question,
        code: &str,
    ) -> Result<Option<Claims>> {
        let address = self.known(&u.issuer, KEPT).await?.addresses.token_endpoint;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", back),
            ("client_id", &u.client_id),
            ("client_secret", &u.client_secret),
            ("code_verifier", &question.verifier),
        ];
        let answer = self.call(self.http.post(address).form(&form)).await;
        let (status, body) = answer.map_err(|why| away(&u.issuer, &why))?;
        if status.is_client_error() {
            // The code is used up or wrong, or our secret is.
            let why: String = String::from_utf8_lossy(&body).chars().take(200).collect();
            tracing::warn!(issuer = u.issuer, %status, why, "an upstream refused a code");
            return Ok(None);
        }
        let tokens: Tokens = serde_json::from_slice(&body)
            .map_err(|e| away(&u.issuer, &format!("{status}: {e}")))?;
        let read = self.read(&u.issuer, &tokens.id_token).await?;
        Ok(read.map(|token| Claims {
            issuer: token.iss,
            subject: token.sub,
            audience: token.aud.into(),
            authorized: token.azp,
            expires_at: token.exp,
            nonce: token.nonce,
            email: token.email,
            email_verified: token
                .email_verified
                .is_some_and(|v| v == true || v == "true"),
            company: token.hd,
            name: token.name,
        }))
    }
}
