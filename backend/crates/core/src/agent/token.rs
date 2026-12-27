//! How a key is written: `idpk_<id>_<secret><check>`
//! (specs/006-machines-and-agents/contracts/http.md). The sum at its end lets a
//! scanner of repositories know one without asking anybody.

use crate::kernel::Uuid;

const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
/// 32 bytes, five bits to a letter.
const SECRET: usize = 52;
/// The same for the four bytes of the sum.
const CHECK: usize = 7;

/// What a text is good for. The three are never taken for each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// Made by hand, with an end of its own.
    Key,
    /// What the app of a connection brings to a program.
    Access,
    /// What it fetches the next one with.
    Refresh,
}

impl Sort {
    fn prefix(self) -> &'static str {
        match self {
            Sort::Key => "idpk",
            Sort::Access => "idpa",
            Sort::Refresh => "idpr",
        }
    }
}

pub(super) fn write(sort: Sort, id: Uuid, secret: &[u8; 32]) -> String {
    let text = format!("{}_{}_{}", sort.prefix(), id.simple(), base32(secret));
    let check = base32(&crc32(text.as_bytes()).to_be_bytes());
    text + &check
}

/// What it is, and of which key. None: nobody ever got this from here.
pub fn read(text: &str) -> Option<(Sort, Uuid)> {
    let (rest, check) = text.split_at_checked(text.len().checked_sub(CHECK)?)?;
    let mut parts = rest.split('_');
    let (prefix, id, secret) = (parts.next()?, parts.next()?, parts.next()?);
    let mut all = [Sort::Key, Sort::Access, Sort::Refresh].into_iter();
    let sort = all.find(|s| s.prefix() == prefix)?;
    let good = parts.next().is_none()
        && secret.len() == SECRET
        && check == base32(&crc32(rest.as_bytes()).to_be_bytes());
    let id = Uuid::try_parse(id)
        .ok()
        .filter(|i| i.simple().to_string() == id)?;
    good.then_some((sort, id))
}

/// RFC 4648, in small letters and without `=`.
fn base32(bytes: &[u8]) -> String {
    let (mut text, mut bits, mut have) = (String::new(), 0u32, 0);
    for byte in bytes {
        bits = bits << 8 | u32::from(*byte);
        have += 8;
        while have >= 5 {
            have -= 5;
            text.push(letter(bits >> have));
        }
    }
    if have > 0 {
        text.push(letter(bits << (5 - have)));
    }
    text
}

fn letter(bits: u32) -> char {
    char::from(LETTERS[(bits & 31) as usize])
}

/// The sum of zip and PNG.
fn crc32(bytes: &[u8]) -> u32 {
    let step = |sum: u32, _| (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg());
    let add = |sum: u32, byte: &u8| (0..8).fold(sum ^ u32::from(*byte), step);
    !bytes.iter().fold(!0, add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_others_write_it() {
        // The check value of CRC-32/ISO-HDLC, and RFC 4648, 10.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        for (bytes, text) in [
            ("", ""),
            ("f", "my"),
            ("foob", "mzxw6yq"),
            ("fooba", "mzxw6ytb"),
        ] {
            assert_eq!(base32(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn what_is_written_is_read() {
        let id = Uuid::from_u128(0x0193_b2c4);
        for sort in [Sort::Key, Sort::Access, Sort::Refresh] {
            let text = write(sort, id, &[7; 32]);
            assert_eq!(text.len(), 4 + 1 + 32 + 1 + SECRET + CHECK);
            assert_eq!(read(&text), Some((sort, id)));
        }
        let text = write(Sort::Key, id, &[7; 32]);
        for bad in [
            String::new(),
            "é".repeat(4),
            text[..text.len() - 1].to_owned(),
            format!("{text}a"),
            text.replace("idpk", "idpr"),
            text.to_uppercase(),
            text.replacen('0', "1", 1),
        ] {
            assert_eq!(read(&bad), None, "{bad}");
        }
    }
}
