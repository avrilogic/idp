//! Proof for an app that a request came through the proxy: a token for this host
//! and one minute. Its key is made at every start and signs nothing else, so that
//! nobody can take it for the one that idp knows.

use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::Result;
use jsonwebtoken::jwk::{Jwk, PublicKeyUse};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::state::Visitor;

/// Seconds.
const LENGTH: i64 = 60;

pub struct Signer {
    key: EncodingKey,
    header: Header,
    /// The public half, for the apps.
    pub published: Value,
}

impl Signer {
    pub fn new() -> Result<Signer> {
        let der = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING)?.to_pkcs8v1()?;
        let key = EncodingKey::from_ec_der(der.as_ref());
        let mut public = Jwk::from_encoding_key(&key, Algorithm::ES256)?;
        let name = Sha256::digest(serde_json::to_vec(&public)?);
        let name = URL_SAFE_NO_PAD.encode(&name[..12]);
        public.common.key_id = Some(name.clone());
        public.common.public_key_use = Some(PublicKeyUse::Signature);
        let mut header = Header::new(Algorithm::ES256);
        (header.typ, header.kid) = (Some("idp-host+jwt".into()), Some(name));
        Ok(Signer {
            key,
            header,
            published: json!({ "keys": [public] }),
        })
    }

    /// Says at `origin` who this is.
    pub fn sign(&self, origin: &str, sub: &str, who: &Visitor, now: i64) -> Result<String> {
        let claims = json!({
            "iss": format!("{origin}/.idp"),
            "aud": origin,
            "sub": sub,
            "preferred_username": who.user,
            "name": who.name,
            "email": who.email,
            "groups": who.groups,
            "iat": now,
            "exp": now + LENGTH,
        });
        Ok(jsonwebtoken::encode(&self.header, &claims, &self.key)?)
    }
}
