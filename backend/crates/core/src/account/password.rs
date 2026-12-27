//! What a new password must be. Length counts, not a mix of characters
//! (NIST 800-63B-4), but a long one that consists of what guessers try first
//! is not long.

use crate::kernel::{Kind, Result, refusal};

pub const MIN_PASSWORD: usize = 15;
pub const MAX_PASSWORD: usize = 200;

/// What must remain without the pieces everybody uses.
const MIN_REST: usize = 8;
const MIN_DIFFERENT: usize = 5;

/// Pieces of the passwords that lead every list of leaked ones, in English
/// and German. Pieces and not whole passwords: with 15 characters at least,
/// the common ones are these, strung together.
const COMMON: &[&str] = &[
    "correcthorsebatterystaple",
    "correct horse battery staple",
    "0123456789",
    "1234567890",
    "123456789",
    "987654321",
    "12345678",
    "1234567",
    "123456",
    "654321",
    "12345",
    "abcdefgh",
    "abcdef",
    "abc123",
    "1q2w3e4r5t",
    "1q2w3e4r",
    "1qaz2wsx",
    "qwertyuiop",
    "qwertzuiop",
    "asdfghjkl",
    "zxcvbnm",
    "yxcvbnm",
    "qwerty",
    "qwertz",
    "asdfgh",
    "asdf",
    "password",
    "passw0rd",
    "p@ssw0rd",
    "p@ssword",
    "p4ssw0rd",
    "passwort",
    "kennwort",
    "geheim",
    "secret",
    "administrator",
    "admin",
    "welcome",
    "willkommen",
    "letmein",
    "iloveyou",
    "ichliebedich",
    "changeme",
    "default",
    "sunshine",
    "princess",
    "football",
    "fussball",
    "baseball",
    "dragon",
    "monkey",
    "master",
    "shadow",
    "superman",
    "batman",
    "starwars",
    "whatever",
    "trustno1",
    "sommer",
    "winter",
    "summer",
    "login",
    "hallo",
    "hello",
];

/// Checks a new password for an account that `about` describes: its name and
/// addresses. Existing passwords are never measured by this.
pub(super) fn check(password: &str, about: &[&str]) -> Result<()> {
    if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&password.chars().count()) {
        return Err(refusal(
            Kind::Invalid,
            format!("password must have {MIN_PASSWORD} to {MAX_PASSWORD} characters"),
        ));
    }
    let mut pieces: Vec<String> = COMMON.iter().map(|s| (*s).to_owned()).collect();
    for text in about {
        let text = text.to_lowercase();
        let parts = text.split(|c: char| !c.is_alphanumeric());
        pieces.extend(parts.filter(|p| p.chars().count() >= 3).map(str::to_owned));
        pieces.push(text);
    }
    pieces.retain(|p| !p.is_empty());
    pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));

    // A mark stays where a piece was, so that its neighbours do not become a
    // new one.
    let mut rest = password.to_lowercase();
    for piece in &pieces {
        rest = rest.replace(piece.as_str(), "\0");
    }
    let mut left: Vec<char> = rest.chars().filter(|c| *c != '\0').collect();
    let long = left.len() >= MIN_REST;
    left.sort_unstable();
    left.dedup();
    if !long || left.len() < MIN_DIFFERENT {
        return Err(refusal(
            Kind::Invalid,
            "this password is easy to guess; take a few words that have nothing to do with each other or with you",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_hard_to_guess() {
        let about = ["Ada Lovelace", "ada.lovelace@example.test"];
        for good in [
            "seven quiet lamps",
            "Tisch-Regen-Kupfer",
            "ada likes seven quiet lamps",
            "kq3v9x0h2m4c8r1t",
            "ünïcödé wörter hier",
        ] {
            check(good, &about).unwrap_or_else(|e| panic!("{good:?}: {e}"));
        }
        for bad in [
            "fourteen chars",
            "aaaaaaaaaaaaaaaaaaaa",
            "abcabcabcabcabcabc",
            "123456789012345",
            "passwordpassword1",
            "Passwort123456789",
            "qwertzuiopasdfgh",
            "AdaLovelace2026!",
            "ada.lovelace@example.test",
            "Sommer2026Sommer2026",
            "correcthorsebatterystaple",
        ] {
            assert!(check(bad, &about).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn both_limits() {
        let long = |n: usize| {
            "abcdefghijk lmnop"
                .chars()
                .cycle()
                .take(n)
                .collect::<String>()
        };
        for (n, fine) in [
            (14, false),
            (15, false),
            (30, true),
            (200, true),
            (201, false),
        ] {
            // 15 of the alphabet leave too little; the length itself is fine.
            assert_eq!(check(&long(n), &[]).is_ok(), fine, "{n}");
        }
        assert!(check("seven red lamps", &[]).is_ok(), "exactly 15");
    }
}
