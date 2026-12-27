//! Proofs that somebody reads a mailbox: a code to type in, or a link. Whoever
//! asks for one learns nothing about the address; whoever has it, does.

use super::people::Service;
use super::{Client, Letter, Site};
use crate::kernel::{Duration, Error, Kind, Result, TenantId, Time, Uuid, refusal};

pub const CODE_LENGTH: Duration = Duration::minutes(10);
pub const LINK_LENGTH: Duration = Duration::hours(1);
/// Wrong codes before one counts no more.
const TRIES: i32 = 5;

/// Mails to one address, and mails asked for from one network, within
/// `MAIL_WINDOW`. Without a limit idp would be a machine for filling mailboxes.
const TO_ADDRESS: i64 = 5;
const FROM_NETWORK: i64 = 30;
pub const MAIL_WINDOW: Duration = Duration::HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A new account.
    Join,
    /// One more address of an account.
    Address,
    /// The way back into an account.
    Recovery,
    /// Signs an administrator in. Not sent: it is made on the machine.
    Emergency,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Secret {
    /// Eight digits. Only so good because it counts for minutes and few tries.
    Code(String),
    /// The hash of a random token.
    Link(Vec<u8>),
}

/// Something that was sent to an address.
#[derive(Clone, Debug, PartialEq)]
pub struct Mailed {
    pub tenant: TenantId,
    pub id: Uuid,
    pub purpose: Purpose,
    pub email: String,
    /// Whose mailbox it shall be, or is.
    pub account: Option<Uuid>,
    pub secret: Secret,
    /// From where it was asked for.
    pub network: String,
    pub created_at: Time,
    pub expires_at: Time,
}

/// How many mails were asked for lately, this one included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub to_address: i64,
    pub from_network: i64,
}

impl Asked {
    fn too_many(self) -> bool {
        self.to_address > TO_ADDRESS || self.from_network > FROM_NETWORK
    }
}

impl Mailed {
    pub(super) fn alive(&self, now: Time) -> bool {
        now < self.expires_at
    }

    /// Checks what somebody typed. `tries` is how often somebody did, this one
    /// included.
    fn check(&self, typed: &str, tries: i32, now: Time) -> Result<()> {
        if tries > TRIES || !self.alive(now) {
            return Err(ask_again());
        }
        let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
        if self.secret != Secret::Code(digits) {
            return Err(refusal(Kind::Invalid, "this code is wrong"));
        }
        Ok(())
    }
}

/// The page offers a new code when it reads this kind of refusal.
fn ask_again() -> Error {
    refusal(
        Kind::Conflict,
        "this code does not count any more; ask for a new one",
    )
}

impl Service {
    /// Counts a mail before it is sent and keeps what is in it.
    pub(super) async fn keep(&self, m: &Mailed) -> Result<()> {
        if self.store.add_mailed(m).await?.too_many() {
            self.store.drop_mailed(m.tenant, m.id).await?;
            return Err(refusal(
                Kind::Exhausted,
                "too many mails were asked for; try again in an hour",
            ));
        }
        Ok(())
    }

    pub(super) fn mailed(
        &self,
        t: TenantId,
        (purpose, secret): (Purpose, Secret),
        email: &str,
        account: Option<Uuid>,
        client: &Client,
    ) -> Mailed {
        let now = (self.now)();
        let length = match secret {
            Secret::Code(_) => CODE_LENGTH,
            Secret::Link(_) => LINK_LENGTH,
        };
        Mailed {
            tenant: t,
            id: (self.new_id)(),
            purpose,
            email: email.to_owned(),
            account,
            secret,
            network: client.network.clone(),
            created_at: now,
            expires_at: now + length,
        }
    }

    /// Sends a code to an address and returns its number.
    pub(super) async fn send_code(
        &self,
        site: &Site,
        (purpose, email): (Purpose, &str),
        account: Option<Uuid>,
        client: &Client,
    ) -> Result<Uuid> {
        self.post.ready().await?;
        let code = self.secrets.new_mail_code();
        let secret = (purpose, Secret::Code(code.clone()));
        let mailed = self.mailed(site.tenant, secret, email, account, client);
        self.keep(&mailed).await?;
        let letter = Letter::Code(code);
        self.post.send(site, email, letter).await?;
        Ok(mailed.id)
    }

    /// What a code was sent for, without a look at the code.
    pub(super) async fn asked(&self, t: TenantId, id: Uuid, purpose: Purpose) -> Result<Mailed> {
        let found = self.store.mailed(t, id).await?;
        found.filter(|m| m.purpose == purpose).ok_or_else(ask_again)
    }

    /// Checks a code and uses it up. Counted before it is looked at, so that
    /// many guesses at once do not slip through together.
    pub(super) async fn use_mailed(&self, m: &Mailed, typed: &str) -> Result<()> {
        let tries = self.store.count_try(m.tenant, m.id).await?;
        m.check(typed, tries.ok_or_else(ask_again)?, (self.now)())
    }

    /// Of two who have the same, one goes on.
    pub(super) async fn spend(&self, m: &Mailed) -> Result<()> {
        if !self.store.drop_mailed(m.tenant, m.id).await? {
            return Err(ask_again());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_counts_for_minutes_and_few_tries() {
        let start = Time::UNIX_EPOCH;
        let m = Mailed {
            tenant: TenantId(Uuid::nil()),
            id: Uuid::nil(),
            purpose: Purpose::Join,
            email: "ada@example.test".into(),
            account: None,
            secret: Secret::Code("01234567".into()),
            network: String::new(),
            created_at: start,
            expires_at: start + CODE_LENGTH,
        };
        for (typed, tries, now, kind) in [
            ("01234567", 1, start, None),
            (" 0123 4567 ", 5, start, None),
            ("01234568", 1, start, Some(Kind::Invalid)),
            ("", 1, start, Some(Kind::Invalid)),
            ("01234567", 6, start, Some(Kind::Conflict)),
            ("01234567", 1, start + CODE_LENGTH, Some(Kind::Conflict)),
        ] {
            let done = m.check(typed, tries, now);
            assert_eq!(
                done.err().and_then(|e| e.kind()),
                kind,
                "{typed:?} {tries} {now}"
            );
        }
    }

    #[test]
    fn limits() {
        for (to_address, from_network, expected) in
            [(5, 5, false), (6, 6, true), (1, 30, false), (1, 31, true)]
        {
            let asked = Asked {
                to_address,
                from_network,
            };
            assert_eq!(asked.too_many(), expected, "{asked:?}");
        }
    }
}
