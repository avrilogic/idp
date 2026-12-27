//! The codes of authenticator apps with `totp-rs`: SHA-1, 6 digits, 30 s, since
//! some apps know nothing else and do not say so.

use idp_core::account::{Codes, NewApp, Site};
use idp_core::kernel::{Result, Time};
use rand::RngExt;
use totp_rs::{Algorithm, Builder, Secret, Totp, TotpError};

/// 160 bits, as RFC 4226 recommends.
const SEED: usize = 20;

pub struct Apps;

fn totp(seed: &[u8], site: &str, email: &str) -> std::result::Result<Totp, TotpError> {
    // A colon would end the name.
    let clean = |s: &str| s.replace(':', " ");
    Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_step_duration(30)
        // A code before and one after: clocks differ, and typing takes a while.
        .with_skew(1)
        .with_secret(seed)
        .with_issuer(Some(clean(site)))
        .with_account_name(clean(email))
        .build()
}

impl Codes for Apps {
    fn new_app(&self, site: &Site, email: &str) -> Result<NewApp> {
        let seed: [u8; SEED] = rand::rng().random();
        let totp = totp(&seed, &site.name, email)?;
        Ok(NewApp {
            secret: totp.secret().to_base32(),
            address: totp.to_url()?,
        })
    }

    fn seed(&self, secret: &str) -> Option<Vec<u8>> {
        let secret = Secret::try_from_base32(secret).ok()?;
        Some(secret.as_ref().to_vec()).filter(|s| s.len() == SEED)
    }

    fn step(&self, seed: &[u8], code: &str, now: Time) -> Option<i64> {
        let now = u64::try_from(now.unix_timestamp()).ok()?;
        let step = totp(seed, "", "").ok()?.check(code, now)?;
        i64::try_from(step).ok()
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::{Duration, TenantId, Uuid};

    use super::*;

    /// The seed and the codes of RFC 6238, appendix B, cut to six digits.
    #[test]
    fn codes_of_the_standard() {
        let seed = b"12345678901234567890";
        let at = |s| Time::UNIX_EPOCH + Duration::seconds(s);
        for (time, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (20_000_000_000, "353130"),
        ] {
            let step = time / 30;
            for (later, expected) in [
                (0, Some(step)),
                (30, Some(step)),
                (-30, Some(step)),
                (90, None),
                (-60, None),
            ] {
                let found = Apps.step(seed, code, at(time + later));
                assert_eq!(found, expected, "{code} {later} s later");
            }
        }
        assert_eq!(Apps.step(seed, "", at(59)), None);
        assert_eq!(Apps.step(seed, "28708", at(59)), None);
    }

    #[test]
    fn a_new_app() {
        let site = Site {
            tenant: TenantId(Uuid::nil()),
            name: "Example: Ltd".into(),
            origin: String::new(),
            open_sign_up: false,
        };
        let new = Apps.new_app(&site, "ada@example.test").unwrap();
        assert_eq!(Apps.seed(&new.secret).unwrap().len(), SEED);
        assert_eq!(
            new.address,
            format!(
                "otpauth://totp/Example%20%20Ltd:ada%40example.test?secret={}&issuer=Example%20%20Ltd",
                new.secret
            )
        );
        assert_ne!(new, Apps.new_app(&site, "ada@example.test").unwrap());
        for no in ["", "short", "ABCDEFGH", "not base 32!"] {
            assert_eq!(Apps.seed(no), None, "{no:?}");
        }
    }
}
