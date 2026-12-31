//! Mails that wait for the mail server. Other modules do not use this
//! directly: a module that has something to tell people declares a small port
//! of its own, and the wiring connects both (`letters.rs` in the server).

use std::sync::Arc;

use crate::kernel::{
    Actor, Clock, Duration, Error, Ids, Kind, Result, TenantId, Time, Uuid, async_trait, refusal,
};

/// One mail to one address.
#[derive(Clone, Debug, PartialEq)]
pub struct Mail {
    pub to: String,
    pub letter: Letter,
}

/// What it says, twice: a mail program shows the one that it can.
#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub subject: String,
    pub text: String,
    pub html: String,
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
    /// The hash of what it tells and whom, if several processes may notice it:
    /// the same is written down once.
    pub event: Option<Vec<u8>>,
}

/// One of several things in one mail.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub title: String,
    pub text: String,
    pub at: Time,
}

/// A mail that still grows: what comes before `until` goes along.
#[derive(Clone, Debug, PartialEq)]
pub struct Growing {
    /// Written out already, so whoever sends it needs to know nothing else.
    pub mail: Waiting,
    /// All that it tells, the oldest first.
    pub things: Vec<Thing>,
    pub until: Time,
}

/// Writes one letter about all of these.
pub type Write<'a> = &'a (dyn Fn(&[Thing]) -> Letter + Send + Sync);

/// Hands mails to a mail server.
#[async_trait]
pub trait Mailer: Send + Sync {
    /// Refuses if the mail server does not answer.
    async fn ready(&self) -> Result<()>;
    /// `id` stays the same when a mail is sent again. Gives up well within
    /// `TURN`, or somebody else would send the same mail meanwhile.
    async fn send(&self, id: Uuid, m: &Mail) -> Result<()>;
}

/// What there is to do for one who wants to send.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// This one, within the turn that began just now.
    Send(Box<Waiting>),
    /// Nothing is due, and the turn is over.
    Nothing,
    /// Somebody else is sending. They look again after each mail, so they also
    /// send what was written down before this question.
    NotMyTurn,
}

/// Keeps the mails that wait, and whose turn it is to send them.
#[async_trait]
pub trait Store: Send + Sync {
    /// Leaves out what has an event that is there already.
    async fn add(&self, mails: &[Waiting], now: Time) -> Result<()>;
    /// Lets the mail with this name grow, one after the other: `grow` gets the
    /// one that waits, if there is one that nobody has begun to send, and says
    /// what takes its place.
    async fn grow(
        &self,
        t: TenantId,
        name: &[u8],
        grow: &(dyn Fn(Option<Growing>) -> Growing + Send + Sync),
    ) -> Result<()>;
    /// Begins or goes on with the turn of `sender`, unless somebody else has
    /// it, and takes the mail that runs out first. It is due again after the
    /// turn, in case its sender is gone then.
    async fn next(&self, t: TenantId, sender: Uuid, now: Time) -> Result<Next>;
    /// It was tried once more in vain.
    async fn put_off(&self, m: &Waiting, until: Time) -> Result<()>;
    /// It is sent, or too old. Only its event stays.
    async fn done(&self, m: &Waiting, now: Time) -> Result<()>;
    /// Forgets the events of mails that were done before.
    async fn forget(&self, t: TenantId, before: Time) -> Result<()>;
}

/// So long one process alone sends, counted anew with each mail. If it is gone,
/// another one goes on after that.
pub const TURN: Duration = Duration::minutes(1);
/// The longest pause between two tries.
const LONGEST_PAUSE: Duration = Duration::hours(1);
/// A mail that grows goes out after this, even if there is more to come: nobody
/// can hold up what warns somebody by changing one thing after the other (T15).
pub const LONGEST_GROWTH: Duration = Duration::minutes(15);
/// So long an event is not told once more.
const REMEMBERED: Duration = Duration::days(30);

pub struct Service {
    pub store: Arc<dyn Store>,
    /// None if no mail server is set.
    pub mailer: Option<Arc<dyn Mailer>>,
    pub hash: fn(&str) -> Vec<u8>,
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

    /// Lets the same letter wait for each address; `deliver` sends it. `length`
    /// is how long it is worth sending. An `event` that several processes may
    /// notice is told to each address once.
    pub async fn post(
        &self,
        t: TenantId,
        to: Vec<String>,
        letter: &Letter,
        length: Duration,
        event: Option<&str>,
    ) -> Result<()> {
        if self.mailer.is_none() {
            return Err(no_server());
        }
        let now = (self.now)();
        let mails = to.into_iter().map(|to| Waiting {
            tenant: t,
            id: (self.new_id)(),
            event: event.map(|e| (self.hash)(&format!("{e}\n{to}"))),
            mail: Mail {
                to,
                letter: letter.clone(),
            },
            tries: 0,
            expires_at: now + length,
        });
        self.store.add(&mails.collect::<Vec<_>>(), now).await
    }

    /// Tells a thing in one mail with what else happens to the same person: the
    /// mail goes out when nothing more has come for `quiet`. One for each
    /// address. `length` is how long it is worth sending.
    pub async fn gather(
        &self,
        who: Actor,
        to: Vec<String>,
        thing: &Thing,
        (quiet, length): (Duration, Duration),
        write: Write<'_>,
    ) -> Result<()> {
        if self.mailer.is_none() {
            return Err(no_server());
        }
        let now = (self.now)();
        for to in to {
            let name = (self.hash)(&format!("{}\n{to}", who.id));
            let grow = |before: Option<Growing>| {
                let (id, mut things) = match before {
                    Some(g) => (g.mail.id, g.things),
                    None => ((self.new_id)(), vec![]),
                };
                things.push(thing.clone());
                Growing {
                    mail: Waiting {
                        tenant: who.tenant,
                        id,
                        mail: Mail {
                            to: to.clone(),
                            letter: write(&things),
                        },
                        tries: 0,
                        expires_at: now + length,
                        event: None,
                    },
                    until: (now + quiet).min(things[0].at + LONGEST_GROWTH),
                    things,
                }
            };
            self.store.grow(who.tenant, &name, &grow).await?;
        }
        Ok(())
    }

    /// Sends what is due, unless somebody else does. Returns the subjects of
    /// what did not go out, each with the reason; it is tried again until it
    /// runs out.
    pub async fn deliver(&self, t: TenantId) -> Result<Vec<(String, Error)>> {
        let Some(mailer) = &self.mailer else {
            return Ok(vec![]);
        };
        let sender = (self.new_id)();
        let mut failed = vec![];
        while let Next::Send(m) = self.store.next(t, sender, (self.now)()).await? {
            let subject = &m.mail.letter.subject;
            if m.expires_at <= (self.now)() {
                let late = refusal(Kind::Precondition, "given up: it is too old");
                failed.push((subject.clone(), late));
                self.store.done(&m, (self.now)()).await?;
            } else if let Err(e) = mailer.send(m.id, &m.mail).await {
                failed.push((subject.clone(), e));
                let until = (self.now)() + pause(m.tries);
                self.store.put_off(&m, until).await?;
            } else {
                self.store.done(&m, (self.now)()).await?;
            }
        }
        Ok(failed)
    }

    /// Drops what is over.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.forget(t, (self.now)() - REMEMBERED).await
    }

    /// Sends one mail right now and says what the mail server says to it.
    pub async fn send_now(&self, m: &Mail) -> Result<()> {
        let mailer = self.mailer.as_ref().ok_or_else(no_server)?;
        mailer.send((self.new_id)(), m).await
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
