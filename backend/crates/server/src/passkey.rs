//! Asks passkeys and checks their answers with `webauthn-rs`.
//!
//! A passkey belongs to the host of the tenant's public address and to no
//! other name, so a page elsewhere cannot use it (T12). The device has to
//! check who holds it (PIN, finger, face): that is why it counts as two factors.

use idp_core::account::{Account, Passkey, Passkeys, Site};
use idp_core::kernel::{Result, Uuid};
use serde_json::{Value, json};
use webauthn_rs::prelude as w;

pub struct Checker;

fn site(s: &Site) -> Result<w::Webauthn> {
    let origin = w::Url::parse(&s.origin)?;
    let host = origin.host_str().unwrap_or_default();
    let builder = w::WebauthnBuilder::new(host, &origin)?.rp_name(&s.name);
    Ok(builder.build()?)
}

/// Questions come wrapped for a function that browsers do not have; what they
/// want is inside.
fn inside(question: &impl serde::Serialize) -> Result<Value> {
    Ok(serde_json::to_value(question)?["publicKey"].take())
}

/// None for an answer that is not right: that is no fault of ours.
fn right<T>(answer: w::WebauthnResult<T>) -> Option<T> {
    answer
        .inspect_err(|e| tracing::info!(error = %e, "the answer of a passkey does not count"))
        .ok()
}

impl Passkeys for Checker {
    fn ask_new(&self, s: &Site, account: &Account) -> Result<(String, String)> {
        let a = account.data();
        let known = a.passkeys.iter().map(|p| p.credential_id.clone());
        let (question, asked) = site(s)?.start_passkey_registration(
            a.id,
            account.email(),
            &a.name,
            Some(known.collect()),
        )?;
        let mut question = inside(&question)?;
        // The device has to find it without being told whose it is: nobody
        // types an address to sign in with a passkey.
        let choice = &mut question["authenticatorSelection"];
        choice["residentKey"] = json!("required");
        choice["requireResidentKey"] = json!(true);
        Ok((question.to_string(), serde_json::to_string(&asked)?))
    }

    fn read_new(&self, s: &Site, asked: &str, answer: &str) -> Result<Option<(Vec<u8>, String)>> {
        let asked: w::PasskeyRegistration = serde_json::from_str(asked)?;
        let Ok(answer) = serde_json::from_str(answer) else {
            return Ok(None);
        };
        let new = right(site(s)?.finish_passkey_registration(&answer, &asked));
        new.map(|key| Ok((key.cred_id().to_vec(), serde_json::to_string(&key)?)))
            .transpose()
    }

    fn ask(&self, s: &Site) -> Result<(String, String)> {
        let (question, asked) = site(s)?.start_discoverable_authentication()?;
        Ok((
            inside(&question)?.to_string(),
            serde_json::to_string(&asked)?,
        ))
    }

    fn claimed(&self, answer: &str) -> Option<(Uuid, Vec<u8>)> {
        let answer: w::PublicKeyCredential = serde_json::from_str(answer).ok()?;
        let account = Uuid::from_slice(answer.get_user_unique_id()?).ok()?;
        Some((account, answer.get_credential_id().to_vec()))
    }

    fn check(&self, s: &Site, asked: &str, answer: &str, key: &Passkey) -> Result<Option<String>> {
        let asked: w::DiscoverableAuthentication = serde_json::from_str(asked)?;
        let mut key: w::Passkey = serde_json::from_str(&key.credential)?;
        let Ok(answer) = serde_json::from_str(answer) else {
            return Ok(None);
        };
        let checked = site(s)?.finish_discoverable_authentication_v2(&answer, asked, &key);
        let Some(seen) = right(checked) else {
            return Ok(None);
        };
        key.update_credential(&seen);
        Ok(Some(serde_json::to_string(&key)?))
    }
}
