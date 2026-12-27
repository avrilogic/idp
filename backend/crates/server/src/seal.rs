//! Seals what must be read again: password hashes and private keys, later also
//! seeds of authenticator apps and secrets for other providers. The key
//! is a file outside the database, so a copy of the database alone opens
//! nothing (T29 of the threat model).
//!
//! AES-256-GCM of `aws-lc-rs`, which also draws the nonces. What a value is
//! for and where it lies is bound in: a value moved to another account or
//! column does not open.
//!
//! ```text
//! sealed = 1 | length of the key id | key id | nonce (12) | ciphertext and tag
//! ```

use aws_lc_rs::aead::{AES_256_GCM, Aad, Nonce, RandomizedNonceKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use idp_core::kernel::{Kind, Result, TenantId, Uuid, refusal};
use rand::RngExt;

const FORMAT: u8 = 1;
const NONCE: usize = 12;

/// Where a sealed value lies.
#[derive(Clone, Copy)]
pub struct Place {
    pub tenant: TenantId,
    /// Table and column.
    pub what: &'static str,
    pub row: Uuid,
}

/// The keys of the file. The first seals, all of them open.
pub struct Keys(Vec<(String, RandomizedNonceKey)>);

impl Keys {
    pub fn load(file: &str) -> Result<Keys> {
        if file.is_empty() {
            return Err(refusal(
                Kind::Invalid,
                "IDP_SEALING_KEY_FILE is missing; `idp seal new-key` writes a key (docu/configuration.md)",
            ));
        }
        let text = std::fs::read_to_string(file)
            .map_err(|e| refusal(Kind::Invalid, format!("read IDP_SEALING_KEY_FILE: {e}")))?;
        Keys::parse(&text)
    }

    /// Reads lines of `<id> <key in base64>`; # begins a comment.
    pub fn parse(text: &str) -> Result<Keys> {
        // Says which line, never what is in it.
        let bad = |n: usize| {
            refusal(
                Kind::Invalid,
                format!("line {n} of the sealing key file is not `<id> <key>`"),
            )
        };
        let mut keys: Vec<(String, RandomizedNonceKey)> = Vec::new();
        // PowerShell puts a mark in front of a file it writes.
        let text = text.trim_start_matches('\u{feff}');
        for (n, line) in (1..).zip(text.lines()) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (id, key) = line.split_once(' ').ok_or_else(|| bad(n))?;
            let key = STANDARD.decode(key.trim()).map_err(|_| bad(n))?;
            let key = RandomizedNonceKey::new(&AES_256_GCM, &key).map_err(|_| bad(n))?;
            if id.len() > 32 || keys.iter().any(|(known, _)| known == id) {
                return Err(bad(n));
            }
            keys.push((id.to_owned(), key));
        }
        if keys.is_empty() {
            return Err(refusal(Kind::Invalid, "the sealing key file has no key"));
        }
        Ok(Keys(keys))
    }

    /// The id of the key that seals.
    pub fn first(&self) -> &str {
        &self.0[0].0
    }

    /// The ids of all keys. They are no secret.
    pub fn ids(&self) -> Vec<String> {
        self.0.iter().map(|(id, _)| id.clone()).collect()
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.iter().any(|(known, _)| known == id)
    }

    /// Whether a value is sealed with the key that seals now.
    pub fn is_newest(&self, sealed: &[u8]) -> bool {
        read_id(sealed).is_some_and(|(id, _)| id == self.first().as_bytes())
    }

    /// A new key as a line for the file.
    pub fn new_line() -> String {
        let mut rng = rand::rng();
        let (id, key): (u32, [u8; 32]) = (rng.random(), rng.random());
        format!("{id:08x} {}", STANDARD.encode(key))
    }

    pub fn seal(&self, place: Place, plain: &[u8]) -> Result<Vec<u8>> {
        let (id, key) = &self.0[0];
        let mut text = plain.to_vec();
        let nonce = key
            .seal_in_place_append_tag(Aad::from(bound(id, place)), &mut text)
            .map_err(|_| std::io::Error::other("sealing failed"))?;
        let mut sealed = vec![FORMAT, id.len().try_into()?];
        sealed.extend(id.as_bytes());
        sealed.extend(nonce.as_ref());
        sealed.extend(text);
        Ok(sealed)
    }

    pub fn open(&self, place: Place, sealed: &[u8]) -> Result<Vec<u8>> {
        let broken =
            || std::io::Error::other(format!("a sealed value ({}) does not open", place.what));
        let (id, rest) = read_id(sealed).ok_or_else(broken)?;
        let (nonce, text) = rest.split_at_checked(NONCE).ok_or_else(broken)?;
        let found = self.0.iter().find(|(known, _)| known.as_bytes() == id);
        let (id, key) = found.ok_or_else(|| {
            std::io::Error::other(format!(
                "a value ({}) is sealed with a key that is not in the file",
                place.what
            ))
        })?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| broken())?;
        let mut text = text.to_vec();
        let plain = key
            .open_in_place(nonce, Aad::from(bound(id, place)), &mut text)
            .map_err(|_| broken())?;
        Ok(plain.to_vec())
    }
}

/// The id of the key a value is sealed with, and what follows.
fn read_id(sealed: &[u8]) -> Option<(&[u8], &[u8])> {
    let (n, rest) = sealed.strip_prefix(&[FORMAT])?.split_first()?;
    rest.split_at_checked(usize::from(*n))
}

/// What a value is bound to. Only the last part varies in length without
/// saying so.
fn bound(id: &str, p: Place) -> Vec<u8> {
    let mut b = vec![FORMAT, u8::try_from(id.len()).unwrap_or(u8::MAX)];
    b.extend(id.as_bytes());
    b.extend(p.tenant.0.as_bytes());
    b.extend(p.row.as_bytes());
    b.extend(p.what.as_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FR-071, T29.
    #[test]
    fn opens_only_in_its_place() {
        let id = Uuid::from_u128;
        let place = Place {
            tenant: TenantId(id(1)),
            what: "accounts.password",
            row: id(2),
        };
        let old = Keys::new_line();
        let keys = Keys::parse(&old).unwrap();
        let sealed = keys.seal(place, b"secret").unwrap();
        assert_eq!(keys.open(place, &sealed).unwrap(), b"secret");
        assert_ne!(sealed, keys.seal(place, b"secret").unwrap());
        assert!(!sealed.windows(6).any(|w| w == b"secret"));

        for moved in [
            Place {
                tenant: TenantId(id(9)),
                ..place
            },
            Place {
                what: "apps.seed",
                ..place
            },
            Place {
                row: id(3),
                ..place
            },
        ] {
            assert!(keys.open(moved, &sealed).is_err());
        }
        for at in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert!(keys.open(place, &changed).is_err(), "byte {at}");
            assert!(keys.open(place, &sealed[..at]).is_err(), "cut at {at}");
        }

        // A new key in front seals, the old one still opens.
        let both = Keys::parse(&format!("# new\n{}\n{old}\n", Keys::new_line())).unwrap();
        assert_eq!(both.open(place, &sealed).unwrap(), b"secret");
        let newer = both.seal(place, b"secret").unwrap();
        assert!(keys.open(place, &newer).is_err());
    }

    #[test]
    fn says_what_is_wrong_with_the_file_but_not_its_content() {
        let key = Keys::new_line();
        for bad in [
            "",
            "# only a comment",
            "abc",
            "id c2hvcnQ=",
            &format!("{key}\n{key}"),
        ] {
            let Err(e) = Keys::parse(bad) else {
                panic!("{bad:?} was taken")
            };
            assert!(!e.to_string().contains(key.split(' ').nth(1).unwrap()));
        }
        assert!(Keys::load("").is_err());
        assert!(Keys::load("/no/such/file").is_err());
    }
}
