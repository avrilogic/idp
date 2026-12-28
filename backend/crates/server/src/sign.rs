//! Signatures: makes the signing keys, signs ID tokens, and reads what
//! programs signed. The algorithm always comes from the key, never from what
//! is to be checked (T5).

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use idp_core::kernel::{self, Kind, Result, TenantId, Uuid, async_trait, refusal};
use idp_core::keys::{Maker, Pair, Purpose};
use idp_core::provider::{Assertion, Claims, Hint, Proven, Sort, Value};
use jsonwebtoken::jwk::{AlgorithmParameters, EllipticCurve, Jwk, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json, json};

const RSA_BITS: aws_lc_rs::rsa::KeySize = aws_lc_rs::rsa::KeySize::Rsa2048;
/// Shorter RSA keys of programs are refused; in base64 without padding.
const RSA_LEAST: usize = 2048 / 8 * 4 / 3;

/// The name of an algorithm in tokens and in the database.
pub fn algorithm(a: kernel::Algorithm) -> &'static str {
    match a {
        kernel::Algorithm::Es256 => "ES256",
        kernel::Algorithm::Rs256 => "RS256",
    }
}

pub fn to_algorithm(s: &str) -> Result<kernel::Algorithm> {
    match s {
        "ES256" => Ok(kernel::Algorithm::Es256),
        "RS256" => Ok(kernel::Algorithm::Rs256),
        _ => Err(std::io::Error::other(format!("unknown algorithm {s:?}")).into()),
    }
}

/// Claims as the standard writes them.
pub fn json(claims: &Claims) -> Json {
    let all = claims.0.iter().map(|(name, value)| {
        let value = match value {
            Value::Text(v) => json!(v),
            Value::Number(v) => json!(v),
            Value::Flag(v) => json!(v),
            Value::List(v) => json!(v),
            Value::Bare(name) => json!({ *name: {} }),
        };
        ((*name).to_owned(), value)
    });
    Json::Object(all.collect::<Map<_, _>>())
}

/// Makes key pairs with aws-lc.
pub struct Generator;

#[async_trait]
impl Maker for Generator {
    async fn make(&self, a: kernel::Algorithm) -> Result<Pair> {
        // An RSA key takes a while.
        tokio::task::spawn_blocking(move || make(a)).await?
    }
}

fn make(a: kernel::Algorithm) -> Result<Pair> {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};

    let der = match a {
        kernel::Algorithm::Es256 => EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING)?
            .to_pkcs8v1()?
            .as_ref()
            .to_vec(),
        kernel::Algorithm::Rs256 => aws_lc_rs::rsa::KeyPair::generate(RSA_BITS)?
            .as_der()?
            .as_ref()
            .to_vec(),
    };
    let private = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(der)
    );
    let (algorithm, key) = signing(a, &private)?;
    let public = Jwk::from_encoding_key(&key, algorithm)?;
    Ok(Pair {
        public: serde_json::to_string(&public)?,
        private,
    })
}

fn signing(a: kernel::Algorithm, private: &str) -> Result<(Algorithm, EncodingKey)> {
    Ok(match a {
        kernel::Algorithm::Es256 => (
            Algorithm::ES256,
            EncodingKey::from_ec_pem(private.as_bytes())?,
        ),
        kernel::Algorithm::Rs256 => (
            Algorithm::RS256,
            EncodingKey::from_rsa_pem(private.as_bytes())?,
        ),
    })
}

/// Signs with the keys of `idp_core::keys`.
pub struct Signer(pub Arc<idp_core::keys::Service>);

impl Signer {
    /// Signs an event (RFC 8417), with a key that signs nothing else.
    pub async fn event(&self, t: TenantId, claims: &Json) -> Result<String> {
        let key = self
            .0
            .active(t, Purpose::Events, kernel::Algorithm::Es256)
            .await?;
        let (algorithm, private) = signing(key.algorithm, &key.pair.private)?;
        let mut header = Header::new(algorithm);
        header.kid = Some(key.id.to_string());
        header.typ = Some("secevent+jwt".to_owned());
        Ok(jsonwebtoken::encode(&header, claims, &private)?)
    }

    /// The public keys for tokens as programs fetch them (RFC 7517).
    pub async fn published(&self, t: TenantId) -> Result<Json> {
        self.key_set(t, Purpose::Tokens).await
    }

    /// Those for events.
    pub async fn published_events(&self, t: TenantId) -> Result<Json> {
        self.key_set(t, Purpose::Events).await
    }

    async fn key_set(&self, t: TenantId, purpose: Purpose) -> Result<Json> {
        let mut all = vec![];
        for key in self.0.published(t, purpose).await? {
            let mut public: Jwk = serde_json::from_str(&key.pair.public)?;
            public.common.key_id = Some(key.id.to_string());
            public.common.public_key_use = Some(PublicKeyUse::Signature);
            all.push(public);
        }
        Ok(json!({ "keys": all }))
    }
}

/// Reads what `key` signed, without a look at the time or the audience: the
/// core has the clock and the rules.
pub(crate) fn read<T: DeserializeOwned>(token: &str, key: &Jwk) -> Option<T> {
    let algorithm = match &key.algorithm {
        AlgorithmParameters::EllipticCurve(_) => Algorithm::ES256,
        AlgorithmParameters::RSA(_) => Algorithm::RS256,
        _ => return None,
    };
    let mut rules = Validation::new(algorithm);
    rules.required_spec_claims.clear();
    rules.validate_exp = false;
    rules.validate_aud = false;
    let key = DecodingKey::from_jwk(key).ok()?;
    let read = jsonwebtoken::decode::<T>(token, &key, &rules).ok()?;
    Some(read.claims)
}

/// What a program signs for one request.
#[cfg(test)]
pub(crate) fn proof(typ: &str, shown: &str, by: &Pair, claims: &Json) -> String {
    let kind = match by.public.contains("\"RSA\"") {
        true => kernel::Algorithm::Rs256,
        false => kernel::Algorithm::Es256,
    };
    let (algorithm, key) = signing(kind, &by.private).unwrap();
    let mut header = Header::new(algorithm);
    header.typ = Some(typ.into());
    header.jwk = Some(serde_json::from_str(shown).unwrap());
    jsonwebtoken::encode(&header, claims, &key).unwrap()
}

/// The two numbers of an EC key on P-256, each written in the only way.
fn numbers(key: &Jwk) -> Option<(String, String)> {
    let AlgorithmParameters::EllipticCurve(p) = &key.algorithm else {
        return None;
    };
    if p.curve != EllipticCurve::P256 {
        return None;
    }
    let number = |text: &str| {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        (bytes.len() == 32).then(|| URL_SAFE_NO_PAD.encode(bytes))
    };
    Some((number(&p.x)?, number(&p.y)?))
}

/// The same for a key that `read_key` has read before. None: an RSA key.
pub fn point(key: &str) -> Option<(String, String)> {
    numbers(&serde_json::from_str(key).ok()?)
}

/// An EC key on P-256 as RFC 7638 writes it, so that the same key is always the
/// same text.
fn plain(key: &Jwk) -> Option<String> {
    let (x, y) = numbers(key)?;
    // Not every pair of numbers is a point.
    DecodingKey::from_jwk(key).ok()?;
    Some(format!(
        r#"{{"crv":"P-256","kty":"EC","x":"{x}","y":"{y}"}}"#
    ))
}

/// Whether a token of this type is the proof of a program for another one
/// (specs/016-service-identity/contracts/http.md).
fn is_program_proof(typ: &str) -> bool {
    let typ = typ.to_ascii_lowercase();
    typ.strip_prefix("application/").unwrap_or(&typ) == "idp-program+jwt"
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl From<OneOrMany> for Vec<String> {
    fn from(all: OneOrMany) -> Vec<String> {
        match all {
            OneOrMany::One(one) => vec![one],
            OneOrMany::Many(all) => all,
        }
    }
}

#[async_trait]
impl idp_core::provider::Signer for Signer {
    async fn sign(
        &self,
        t: TenantId,
        with: kernel::Algorithm,
        sort: Sort,
        claims: &Claims,
    ) -> Result<String> {
        let key = self.0.active(t, Purpose::Tokens, with).await?;
        let (algorithm, private) = signing(with, &key.pair.private)?;
        let mut header = Header::new(algorithm);
        header.kid = Some(key.id.to_string());
        if sort == Sort::Logout {
            header.typ = Some("logout+jwt".to_owned());
        }
        Ok(jsonwebtoken::encode(&header, &json(claims), &private)?)
    }

    async fn read_own(&self, t: TenantId, token: &str) -> Result<Option<Hint>> {
        #[derive(Deserialize)]
        struct Own {
            iss: String,
            aud: String,
            sid: String,
        }
        let Ok(header) = jsonwebtoken::decode_header(token) else {
            return Ok(None);
        };
        let keys = self.0.published(t, Purpose::Tokens).await?;
        let named = keys
            .iter()
            .find(|k| header.kid.as_deref() == Some(&k.id.to_string()));
        let Some(key) = named else {
            return Ok(None); // Older than our keys, or not ours.
        };
        let read = read::<Own>(token, &serde_json::from_str(&key.pair.public)?);
        Ok(read.and_then(|own| {
            Some(Hint {
                issuer: own.iss,
                client: own.aud,
                sid: Uuid::parse_str(&own.sid).ok()?,
            })
        }))
    }

    fn read_key(&self, key: &str) -> Result<String> {
        let bad = |text: &str| Err(refusal(Kind::Invalid, text));
        let Ok(raw) = serde_json::from_str::<Json>(key) else {
            return bad("the key is no JSON Web Key");
        };
        if raw.get("d").is_some() || raw.get("k").is_some() {
            return bad("this is the private key; keep it, and give idp the public one");
        }
        let Ok(key) = serde_json::from_value::<Jwk>(raw) else {
            return bad("the key is no JSON Web Key");
        };
        let good = match &key.algorithm {
            AlgorithmParameters::EllipticCurve(p) => p.curve == EllipticCurve::P256,
            AlgorithmParameters::RSA(p) => p.n.len() >= RSA_LEAST,
            _ => false,
        };
        if !good || DecodingKey::from_jwk(&key).is_err() {
            return bad("the key must be an EC key on P-256 or an RSA key with 2048 bits or more");
        }
        Ok(serde_json::to_string(&key)?)
    }

    fn plain_key(&self, key: &str) -> Result<String> {
        let key: Jwk = serde_json::from_str(&self.read_key(key)?)?;
        plain(&key).ok_or_else(|| refusal(Kind::Invalid, "the key must be an EC key on P-256"))
    }

    fn read_proof(&self, token: &str) -> Option<Proven> {
        #[derive(Deserialize)]
        struct Raw {
            htm: String,
            htu: String,
            iat: f64,
            jti: String,
        }
        let header = jsonwebtoken::decode_header(token).ok()?;
        if header.typ.as_deref() != Some("dpop+jwt") {
            return None;
        }
        let key = header.jwk?;
        let own = plain(&key)?;
        let raw = read::<Raw>(token, &key)?;
        Some(Proven {
            key: own,
            method: raw.htm,
            address: raw.htu,
            #[allow(clippy::cast_possible_truncation)]
            made_at: raw.iat as i64,
            id: raw.jti,
        })
    }

    fn read_assertion(&self, token: &str, keys: &[&str]) -> Option<Assertion> {
        #[derive(Deserialize)]
        struct Raw {
            iss: String,
            sub: String,
            aud: OneOrMany,
            exp: f64,
            jti: String,
        }
        // With the same key a program proves itself to others. What it made out
        // for them is no assertion, whatever it says (T62). One without a type
        // is good, as RFC 10070 wants it.
        let header = jsonwebtoken::decode_header(token).ok()?;
        if header.typ.is_some_and(|typ| is_program_proof(&typ)) {
            return None;
        }
        let keys = keys.iter().filter_map(|k| serde_json::from_str(k).ok());
        let raw = keys.into_iter().find_map(|key| read::<Raw>(token, &key))?;
        Some(Assertion {
            issuer: raw.iss,
            subject: raw.sub,
            audience: raw.aud.into(),
            // Some write a fraction. What is out of range ends at the edge.
            #[allow(clippy::cast_possible_truncation)]
            expires_at: raw.exp as i64,
            id: raw.jti,
        })
    }
}

#[cfg(test)]
mod tests {
    use idp_core::provider::Signer as _;

    use super::*;

    fn signer() -> Signer {
        struct Nowhere;
        #[async_trait]
        impl idp_core::keys::Store for Nowhere {
            async fn all(&self, _: TenantId) -> Result<Vec<idp_core::keys::Key>> {
                Ok(vec![])
            }
            async fn change(
                &self,
                _: TenantId,
                _: &[idp_core::keys::Change],
                _: &[idp_core::kernel::Note],
            ) -> Result<()> {
                Ok(())
            }
        }
        Signer(Arc::new(idp_core::keys::Service {
            store: Arc::new(Nowhere),
            maker: Arc::new(Generator),
            now: || idp_core::kernel::Time::UNIX_EPOCH,
            new_id: Uuid::now_v7,
        }))
    }

    fn assertion(header: &Header, key: &EncodingKey) -> String {
        let claims = json!({ "iss": "a", "sub": "a", "aud": "b", "exp": 12.5, "jti": "1" });
        jsonwebtoken::encode(header, &claims, key).unwrap()
    }

    #[test]
    fn both_algorithms_sign_and_the_key_decides() {
        let mut pairs = vec![];
        for a in [kernel::Algorithm::Es256, kernel::Algorithm::Rs256] {
            let pair = make(a).unwrap();
            assert!(!pair.public.contains("\"d\""), "the public half only");
            let (algorithm, key) = signing(a, &pair.private).unwrap();
            let token = assertion(&Header::new(algorithm), &key);
            pairs.push((pair.public, token));
        }
        let s = signer();
        for (i, (public, _)) in pairs.iter().enumerate() {
            let public = s.read_key(public).unwrap();
            for (j, (_, token)) in pairs.iter().enumerate() {
                let read = s.read_assertion(token, &[&public]);
                assert_eq!(read.is_some(), i == j, "key {i}, token {j}");
            }
            // The public key as the secret of an HMAC, and no signature at all.
            let hmac = EncodingKey::from_secret(public.as_bytes()).unwrap();
            let forged = assertion(&Header::new(Algorithm::HS256), &hmac);
            assert_eq!(s.read_assertion(&forged, &[&public]), None);
            let mut parts = pairs[i].1.split('.');
            let (_, claims) = (parts.next(), parts.next().unwrap());
            let none = "eyJhbGciOiJub25lIn0"; // {"alg":"none"}
            for forged in [format!("{none}.{claims}."), format!("{none}.{claims}")] {
                assert_eq!(s.read_assertion(&forged, &[&public]), None);
            }
        }
        let read = s.read_assertion(&pairs[1].1, &[&pairs[0].0, &pairs[1].0]);
        let read = read.unwrap();
        assert_eq!((read.audience, read.expires_at), (vec!["b".into()], 12));
    }

    /// T62: what a program made out for another one is nothing for idp, though the
    /// key is the same.
    #[test]
    fn a_proof_for_a_program_is_no_assertion() {
        let pair = make(kernel::Algorithm::Es256).unwrap();
        let (algorithm, key) = signing(kernel::Algorithm::Es256, &pair.private).unwrap();
        for (typ, good) in [
            (None, true),
            (Some("JWT"), true),
            (Some("client-authentication+jwt"), true),
            (Some("idp-program+jwt"), false),
            (Some("application/IDP-program+jwt"), false),
        ] {
            let mut header = Header::new(algorithm);
            header.typ = typ.map(str::to_owned);
            let token = assertion(&header, &key);
            let read = signer().read_assertion(&token, &[&pair.public]);
            assert_eq!(read.is_some(), good, "{typ:?}");
        }
        let rsa = make(kernel::Algorithm::Rs256).unwrap();
        assert!(point(&pair.public).is_some() && point(&rsa.public).is_none());
    }

    #[test]
    fn a_proof_names_its_own_key() {
        let s = signer();
        let pair = make(kernel::Algorithm::Es256).unwrap();
        let other = make(kernel::Algorithm::Es256).unwrap();
        let rsa = make(kernel::Algorithm::Rs256).unwrap();
        let claims =
            json!({ "htm": "POST", "htu": "https://idp.internal/x", "iat": 12, "jti": "1" });
        let read = s.read_proof(&proof("dpop+jwt", &pair.public, &pair, &claims));
        let read = read.unwrap();
        assert_eq!(read.key, s.plain_key(&pair.public).unwrap());
        assert_eq!((read.method.as_str(), read.made_at), ("POST", 12));
        for (what, bad) in [
            (
                "another key shown",
                proof("dpop+jwt", &other.public, &pair, &claims),
            ),
            ("something else", proof("JWT", &pair.public, &pair, &claims)),
            ("RSA", proof("dpop+jwt", &rsa.public, &rsa, &claims)),
            ("nothing", String::new()),
        ] {
            assert_eq!(s.read_proof(&bad), None, "{what}");
        }

        // What stands beside the key makes no other key of it.
        let mut same: Json = serde_json::from_str(&pair.public).unwrap();
        (same["kid"], same["use"]) = (json!("a"), json!("sig"));
        assert_eq!(s.plain_key(&same.to_string()).unwrap(), read.key);
        same["d"] = json!("secret");
        assert!(s.plain_key(&same.to_string()).is_err());
        assert!(s.plain_key(&rsa.public).is_err());
    }

    #[test]
    fn which_keys_a_program_may_bring() {
        let s = signer();
        let public = make(kernel::Algorithm::Es256).unwrap().public;
        let mut private: Json = serde_json::from_str(&public).unwrap();
        private["d"] = json!("secret");
        let short = json!({ "kty": "RSA", "n": "AQAB".repeat(40), "e": "AQAB" });
        for bad in [
            "",
            "{}",
            "ssh-ed25519 AAAA",
            &private.to_string(),
            &short.to_string(),
            r#"{"kty":"oct","k":"c2VjcmV0"}"#,
            r#"{"kty":"OKP","crv":"Ed25519","x":"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"}"#,
        ] {
            assert!(s.read_key(bad).is_err(), "{bad}");
        }
    }
}
