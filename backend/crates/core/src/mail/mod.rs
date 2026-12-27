//! Mails that wait for the mail server. Other modules do not use this
//! directly: a module that has something to tell people declares a small port
//! of its own, and the wiring connects both (`letters.rs` in the server).

use std::sync::Arc;

use crate::kernel::{
    Clock, Duration, Error, Ids, Kind, Result, TenantId, Time, Uuid, async_trait, refusal,
};

/// One plain-text mail to one address.
#[derive(Clone, Debug, PartialEq)]
pub struct Mail {
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// A mail until the mail server has taken it.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub tenant: TenantId,
    pub id: Uuid,
    pub mail: Mail,
    /// How often it was tried.
    pub tries: i32,
    /// When it is worth nothing any more: a code runs out.
    pub expires_at: Time,
}

/// Hands mails to a mail server.
#[async_trait]
pub trait Mailer: Send + Sync {
    /// Refuses if the mail server does not answer.
    async fn ready(&self) -> Result<()>;
    async fn send(&self, m: &Mail) -> Result<()>;
}

/// Keeps the mails that wait.
#[async_trait]
pub trait Store: Send + Sync {
    async fn add(&self, mails: &[Waiting], now: Time) -> Result<()>;
    /// Returns what is due and puts it off until `again`, so that nobody else
    /// sends it meanwhile.
    async fn take(&self, t: TenantId, now: Time, again: Time) -> Result<Vec<Waiting>>;
    /// It was tried once more in vain.
    async fn put_off(&self, m: &Waiting, until: Time) -> Result<()>;
    async fn remove(&self, m: &Waiting) -> Result<()>;
}

/// So long somebody who took a mail has to send it. Longer than the mail
/// server may think about it.
const TAKEN: Duration = Duration::minutes(5);
/// The longest pause between two tries.
const LONGEST_PAUSE: Duration = Duration::hours(1);

pub struct Service {
    pub store: Arc<dyn Store>,
    /// None if no mail server is set.
    pub mailer: Option<Arc<dyn Mailer>>,
    pub now: Clock,
    pub new_id: Ids,
}

fn no_server() -> Error {
    refusal(
        Kind::Precondition,
        "no mail can be sent: no mail server is set",
    )
}

impl Service {
    /// Refuses if no mail can go out at the moment. Whoever is about to do
    /// something that is worth nothing without its mail asks before.
    pub async fn ready(&self) -> Result<()> {
        let mailer = self.mailer.as_ref().ok_or_else(no_server)?;
        mailer.ready().await
    }

    /// Lets the same mail wait for each address; `deliver` sends it. `length`
    /// is how long it is worth sending.
    pub async fn post(
        &self,
        t: TenantId,
        to: Vec<String>,
        (subject, text): (&str, &str),
        length: Duration,
    ) -> Result<()> {
        if self.mailer.is_none() {
            return Err(no_server());
        }
        let now = (self.now)();
        let mails = to.into_iter().map(|to| Waiting {
            tenant: t,
            id: (self.new_id)(),
            mail: Mail {
                to,
                subject: subject.to_owned(),
                text: text.to_owned(),
            },
            tries: 0,
            expires_at: now + length,
        });
        self.store.add(&mails.collect::<Vec<_>>(), now).await
    }

    /// Sends what is due. Returns the subjects of what did not go out, each
    /// with the reason; it is tried again until it runs out.
    pub async fn deliver(&self, t: TenantId) -> Result<Vec<(String, Error)>> {
        let Some(mailer) = &self.mailer else {
            return Ok(vec![]);
        };
        let now = (self.now)();
        let mut failed = vec![];
        for m in self.store.take(t, now, now + TAKEN).await? {
            if m.expires_at <= now {
                let late = refusal(Kind::Precondition, "given up: it is too old");
                self.store.remove(&m).await?;
                failed.push((m.mail.subject, late));
            } else if let Err(e) = mailer.send(&m.mail).await {
                self.store.put_off(&m, now + pause(m.tries)).await?;
                failed.push((m.mail.subject, e));
            } else {
                self.store.remove(&m).await?;
            }
        }
        Ok(failed)
    }

    /// Sends one mail right now and says what the mail server says to it.
    pub async fn send_now(&self, m: &Mail) -> Result<()> {
        self.mailer.as_ref().ok_or_else(no_server)?.send(m).await
    }
}

/// How long to wait after so many tries before: 1, 2, 4 … minutes.
fn pause(tries: i32) -> Duration {
    let factor = 2_i32.saturating_pow(tries.clamp(0, 10).unsigned_abs());
    (Duration::MINUTE * factor).min(LONGEST_PAUSE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses() {
        for (tries, minutes) in [(0, 1), (1, 2), (3, 8), (5, 32), (6, 60), (1000, 60)] {
            assert_eq!(pause(tries), Duration::minutes(minutes), "{tries}");
        }
    }
}
