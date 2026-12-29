//! What people say about themselves: their name and a photo. Neither opens
//! anything, so being signed in is enough to change them, and no mail tells it.

use super::factors::Change;
use super::{Client, Service, SignedIn};
use crate::kernel::{Kind, Result, refusal};

pub const MAX_PHOTO: usize = 200_000;

/// Takes only what every browser shows as a picture, told by how it begins. The
/// web app makes photos small and leaves out what a camera wrote into them.
fn check_photo(data: &[u8]) -> Result<()> {
    if data.len() > MAX_PHOTO {
        return Err(refusal(
            Kind::Invalid,
            format!("a photo has at most {} kB", MAX_PHOTO / 1000),
        ));
    }
    let webp = data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP");
    let known = [&b"\xFF\xD8\xFF"[..], b"\x89PNG\r\n\x1A\n"];
    if webp || known.iter().any(|start| data.starts_with(start)) {
        return Ok(());
    }
    Err(refusal(
        Kind::Invalid,
        "a photo has to be a JPEG, a PNG or a WebP",
    ))
}

impl Service {
    pub async fn rename(&self, me: &SignedIn, name: &str, client: &Client) -> Result<()> {
        let mut account = me.account.clone();
        let change = Change {
            ends: account.rename(name)?,
            account,
            action: "account.rename",
            which: (None, None),
            news: None,
        };
        self.apply(me, change, client).await
    }

    pub async fn set_language(&self, me: &SignedIn, tag: &str, client: &Client) -> Result<()> {
        let mut account = me.account.clone();
        let ends = account.set_language(tag)?;
        let after = account.data().language.clone();
        let change = Change {
            ends,
            account,
            action: "account.set_language",
            which: (me.account.data().language.clone(), after),
            news: None,
        };
        self.apply(me, change, client).await
    }

    pub async fn photo(&self, me: &SignedIn) -> Result<Option<Vec<u8>>> {
        self.store
            .photo(me.session.tenant, me.session.account)
            .await
    }

    /// Takes another photo, or none.
    pub async fn set_photo(&self, me: &SignedIn, data: &[u8], client: &Client) -> Result<()> {
        let (action, data) = match data {
            [] => ("account.remove_photo", None),
            data => ("account.set_photo", Some(data)),
        };
        data.map(check_photo).transpose()?;
        let note = self.note(me, client, action, "account", me.session.account);
        self.store.save_photo(me.actor(), data, &note).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_a_photo() {
        for (data, ok) in [
            (&b"\xFF\xD8\xFF\xE0 and on"[..], true),
            (b"\x89PNG\r\n\x1A\n and on", true),
            (b"RIFF\x10\0\0\0WEBPVP8 ", true),
            (b"RIFF\x10\0\0\0WAVE", false),
            (b"RIFF", false),
            (b"GIF89a", false),
            (b"<svg onload=\"alert(1)\">", false),
        ] {
            assert_eq!(check_photo(data).is_ok(), ok, "{data:?}");
        }
        let mut big = vec![0; MAX_PHOTO];
        big[..3].copy_from_slice(b"\xFF\xD8\xFF");
        assert!(check_photo(&big).is_ok());
        big.push(0);
        assert!(check_photo(&big).is_err());
    }
}
