//! Implements the core's `Secrets` of accounts and of programs with argon2id,
//! SHA-256 and the system's randomness.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::account::Secrets;
use idp_core::agent;
use idp_core::kernel::{Kind, Result, async_trait, refusal};
use idp_core::provider;
use rand::RngExt;
use rand::distr::Alphanumeric;
use scrypt::Scrypt;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

/// Letters that nobody takes for a digit or for each other (Crockford's
/// base 32); 5 bits each.
const CODE_LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// Consonants alone, so that no word comes out of them (RFC 8628, section 6.1).
const CONSONANTS: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";

/// How long a sign-in waits for its turn.
const PATIENCE: Duration = Duration::from_secs(5);

/// Hashes at most four passwords at a time, so a burst of sign-ins cannot use
/// up the memory, and never on a thread that serves requests (T28).
pub struct Argon {
    slots: Arc<Semaphore>,
    waiting: AtomicUsize,
}

impl Default for Argon {
    fn default() -> Self {
        Self {
            slots: Arc::new(Semaphore::new(4)),
            waiting: AtomicUsize::new(0),
        }
    }
}

/// Counts somebody who waits, until it is dropped: whoever waits may go.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Waiting(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The minimum OWASP recommends for argon2id: 19 MiB, 2 passes, 1 thread.
fn argon() -> Argon2<'static> {
    let params = Params::new(19 * 1024, 2, 1, Some(32)).expect("constant parameters");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Most that a hash of somebody else may cost: 64 MiB and 4 passes of argon2id;
/// scrypt with N 2^17, r 8 and p 1, or as much work in another way.
fn is_bearable(hash: &PasswordHash) -> bool {
    let number = |name: &str| hash.params.get_decimal(name).unwrap_or(u32::MAX);
    match hash.algorithm.as_str() {
        "argon2id" => number("m") <= 64 << 10 && number("t") <= 4 && number("p") <= 4,
        "scrypt" => {
            let (ln, r, p) = (number("ln"), number("r"), number("p"));
            ln <= 17 && r <= 8 && p <= 16 && (u64::from(r * p) << ln) <= 8 << 17
        }
        _ => false,
    }
}

fn fits(hash: &str, password: &[u8]) -> bool {
    let Some(hash) = PasswordHash::new(hash).ok().filter(is_bearable) else {
        return false;
    };
    match hash.algorithm.as_str() {
        "scrypt" => Scrypt::default().verify_password(password, &hash).is_ok(),
        _ => argon().verify_password(password, &hash).is_ok(),
    }
}

impl Argon {
    /// How many wait for their turn.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    async fn run<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
        let waiting = Waiting::new(&self.waiting);
        let turn = tokio::time::timeout(PATIENCE, self.slots.clone().acquire_owned()).await;
        drop(waiting);
        let Ok(slot) = turn else {
            return Err(refusal(
                Kind::Exhausted,
                "many people are signing in right now; try again in a moment",
            ));
        };
        let slot = slot?;
        let done = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            work()
        });
        Ok(done.await?)
    }
}

fn random(n: usize) -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(n)
        .map(char::from)
        .collect()
}

/// A name or a proof that nobody can guess (256 bits).
pub fn token() -> String {
    random(43)
}

/// Tells texts apart.
pub fn digest(text: &str) -> Vec<u8> {
    Sha256::digest(text).to_vec()
}

#[async_trait]
impl Secrets for Argon {
    async fn hash_password(&self, password: &str) -> Result<String> {
        let password = password.to_owned();
        let hash = self
            .run(move || {
                argon()
                    .hash_password(password.as_bytes())
                    .map(|h| h.to_string())
            })
            .await?;
        Ok(hash?)
    }

    async fn verify_password(&self, hash: &str, password: &str) -> Result<bool> {
        let (hash, password) = (hash.to_owned(), password.to_owned());
        self.run(move || {
            PasswordHash::new(&hash)
                .is_ok_and(|h| argon().verify_password(password.as_bytes(), &h).is_ok())
        })
        .await
    }

    async fn fits_foreign(&self, hash: &str, password: &str) -> Result<bool> {
        let (hash, password) = (hash.to_owned(), password.to_owned());
        self.run(move || fits(&hash, password.as_bytes())).await
    }

    fn new_password(&self) -> String {
        random(24).to_lowercase()
    }

    fn new_token(&self) -> String {
        random(32)
    }

    fn new_recovery_code(&self) -> String {
        let mut rng = rand::rng();
        let letter = || char::from(CODE_LETTERS[rng.random_range(0..CODE_LETTERS.len())]);
        std::iter::repeat_with(letter).take(16).collect()
    }

    fn new_mail_code(&self) -> String {
        format!("{:08}", rand::rng().random_range(0..100_000_000))
    }

    /// Tokens and recovery codes are random, so a fast hash is enough.
    fn hash(&self, text: &str) -> Vec<u8> {
        digest(text)
    }
}

impl provider::Secrets for Argon {
    fn new_token(&self) -> String {
        token() // also as the secret of a program
    }

    fn new_code(&self) -> String {
        let mut rng = rand::rng();
        let letter = || char::from(CONSONANTS[rng.random_range(0..CONSONANTS.len())]);
        std::iter::repeat_with(letter).take(8).collect()
    }

    fn hash(&self, text: &str) -> Vec<u8> {
        Secrets::hash(self, text)
    }

    fn challenge(&self, verifier: &str) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
    }
}

impl agent::Secrets for Argon {
    fn new_secret(&self) -> [u8; 32] {
        rand::rng().random()
    }

    fn new_token(&self) -> String {
        token()
    }

    fn hash(&self, text: &str) -> Vec<u8> {
        Secrets::hash(self, text)
    }

    fn challenge(&self, verifier: &str) -> String {
        provider::Secrets::challenge(self, verifier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_right_password_passes() {
        let s = Argon::default();
        let hash = s.hash_password("correct horse battery").await.unwrap();
        assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert_ne!(
            hash,
            s.hash_password("correct horse battery").await.unwrap()
        );
        assert!(
            s.verify_password(&hash, "correct horse battery")
                .await
                .unwrap()
        );
        // Made by another argon2id implementation (Go's x/crypto).
        let other = "$argon2id$v=19$m=19456,t=2,p=1$3D2pi5UvWwbQmDbRzRoXhQ$z1oovjdldZyQ/tBStg+MxlOyP0f6nIoLoRqdmegsdwk";
        assert!(
            s.verify_password(other, "correct horse battery")
                .await
                .unwrap()
        );
        for (hash, password) in [(hash.as_str(), "wrong"), ("", ""), ("x", "x")] {
            assert!(!s.verify_password(hash, password).await.unwrap());
        }
    }

    /// T18, T28: what programs have, and nothing that takes a server's memory.
    #[tokio::test]
    async fn hashes_of_programs() {
        let s = Argon::default();
        // Made by Node's crypto.scryptSync with N 16384, r 8, p 1.
        let scrypt = "$scrypt$ln=14,r=8,p=1$MDEyMzQ1Njc4OWFiY2RlZg$ebnHHTApWa0oNoXTYCCHxLXDaejcvcTRQhZaD1OJNCE";
        let argon = "$argon2id$v=19$m=19456,t=2,p=1$3D2pi5UvWwbQmDbRzRoXhQ$z1oovjdldZyQ/tBStg+MxlOyP0f6nIoLoRqdmegsdwk";
        for (hash, password, fits) in [
            (scrypt, "correct horse battery", true),
            (scrypt, "wrong", false),
            (argon, "correct horse battery", true),
            (argon, "wrong", false),
            (
                &scrypt.replace("ln=14", "ln=18"),
                "correct horse battery",
                false,
            ),
            (
                &scrypt.replace("r=8", "r=800"),
                "correct horse battery",
                false,
            ),
            (
                &argon.replace("m=19456", "m=1048576"),
                "correct horse battery",
                false,
            ),
            (
                &argon.replace("t=2", "t=900"),
                "correct horse battery",
                false,
            ),
            ("$2b$12$abcdefghijklmnopqrstuv", "x", false),
            ("", "", false),
        ] {
            assert_eq!(
                s.fits_foreign(hash, password).await.unwrap(),
                fits,
                "{hash}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_for_ever() {
        let s = Argon::default();
        let _busy = s.slots.acquire_many(4).await.unwrap();
        let e = s.hash_password("x").await.unwrap_err();
        assert_eq!(e.kind(), Some(Kind::Exhausted));
    }

    #[test]
    fn secrets_are_random() {
        let s = Argon::default();
        let token = || Secrets::new_token(&s);
        assert_eq!((s.new_password().len(), token().len()), (24, 32));
        assert_ne!(token(), token());
        let code = s.new_recovery_code();
        assert!(code.len() == 16 && code.bytes().all(|b| CODE_LETTERS.contains(&b)));
        assert_ne!(code, s.new_recovery_code());
        assert_eq!(Secrets::hash(&s, "a").len(), 32);
        // The example of RFC 7636, appendix B.
        assert_eq!(
            provider::Secrets::challenge(&s, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
