//! What programs hear of (specs/002-confirmed-sign-in/contracts/http.md): that
//! somebody is signed in there, that it is over, and what becomes of the
//! accounts they know. The events of a [`Stream`] are numbered one after the
//! other and stay until the program has taken them. After a gap it compares:
//! a [`Picture`] says how everything is as of a number. Whoever is gone for good
//! stays an open deletion at a program until it has cleared up
//! (specs/018-open-deletions/spec.md).

use std::sync::Arc;

use crate::kernel::{
    Admin, Clock, Duration, Ids, Kind, Note, Result, TenantId, Time, Uuid, async_trait, refusal,
};

/// What nobody took for so long is dropped with its stream; then the program
/// has to compare (FR-102).
pub const KEPT: Duration = Duration::days(30);
/// Events in one answer at most.
pub const MOST: usize = 1000;
/// Open deletions of one program that are shown at most.
pub const SHOWN: i64 = 100;
/// A program may ask for a trial so often.
const TRIALS_APART: Duration = Duration::MINUTE;
/// A session that the program does not know is still on its way there until then:
/// longer than a code lives.
const UNDER_WAY: Duration = Duration::minutes(6);

/// One for each program that asks.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub id: Uuid,
    /// Number of the last event.
    pub last: i64,
    pub asked_at: Time,
    pub verified_at: Option<Time>,
}

/// What somebody shows of an account to a program, by the scopes it asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub name: Option<String>,
    pub username: Option<String>,
    /// The language that they read, if they said so.
    pub language: Option<String>,
    /// It is confirmed.
    pub email: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Somebody gets a code; `txn` is the nonce of the request.
    Established {
        sid: Uuid,
        txn: Option<String>,
        acr: String,
        amr: Vec<String>,
    },
    Ended {
        sid: Uuid,
    },
    /// Nothing of the account goes on at the program: closed, or not allowed
    /// there any more (P4).
    Closed,
    Opened,
    /// For good.
    Gone,
    Changed(Shown),
    /// The program wanted to hear something.
    Check(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub number: i64,
    pub at: Time,
    /// None only with [`What::Check`].
    pub account: Option<Uuid>,
    pub what: What,
}

/// An answer to a question.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub epoch: i64,
    pub stream: Uuid,
    /// Of the last event there is, in this answer or not.
    pub last: i64,
    pub events: Vec<Event>,
    pub more: bool,
}

/// A session of the program, as idp has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub sid: Uuid,
    pub account: Uuid,
    pub acr: String,
    pub amr: Vec<String>,
    /// As long as nobody redeemed the code.
    pub txn: Option<String>,
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Closed,
    Gone,
    /// idp has never heard of it.
    Unknown,
}

/// How everything is, as of an event.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub epoch: i64,
    pub stream: Uuid,
    pub number: i64,
    pub sessions: Vec<Session>,
    /// None: the program may not know more than the state.
    pub accounts: Vec<(Uuid, State, Option<Shown>)>,
}

/// How idp learns that a program has cleared up after somebody who is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearingUp {
    /// It names all its accounts when it compares: whoever is missing there.
    Said,
    /// It hears who is gone, and does not say whom it has.
    NotSaid,
    /// It has no stream, so it has not heard of it either.
    NotHeard,
}

/// A program that may still have something of people who are gone for good.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenDeletions {
    pub client: String,
    pub clearing_up: ClearingUp,
    /// All of them.
    pub count: i64,
    /// The first [`SHOWN`], the longest gone first.
    pub accounts: Vec<(Uuid, Time)>,
}

/// What a program has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub sessions: Vec<Uuid>,
    pub accounts: Vec<Uuid>,
    /// These are all that it connects with ours; whoever is missing is its own.
    pub all_accounts: bool,
    /// Those of them who administer something there. None: idp has to know it
    /// from the rights that it gave.
    pub administrators: Option<Vec<Uuid>>,
    /// How many accounts it still has by itself.
    pub kept_there: Option<i64>,
}

/// Keeps streams and their events. Every method is one transaction. The events
/// themselves are written by whatever causes them.
#[async_trait]
pub trait Store: Send + Sync {
    /// Drops the events with these numbers, gives a number to what is new, and
    /// returns the next ones, `most` at most. None: there is no stream.
    async fn take(
        &self,
        t: TenantId,
        client: &str,
        done: &[i64],
        most: usize,
        now: Time,
    ) -> Result<Option<Batch>>;
    /// How everything is. Opens the stream `id` if there is none, drops all that
    /// waits, and ends the sessions from before `old` that the program does not
    /// have. Forgets the accounts that it does not name if it says that it names
    /// all: they are its own again, or it has cleared up after them.
    async fn compare(
        &self,
        t: TenantId,
        client: &str,
        known: &Known,
        id: Uuid,
        old: Time,
        now: Time,
    ) -> Result<Picture>;
    /// Opens a stream; false: there is one.
    async fn open(&self, t: TenantId, client: &str, id: Uuid, now: Time) -> Result<bool>;
    async fn stream(&self, t: TenantId, client: &str) -> Result<Option<Stream>>;
    async fn close(&self, t: TenantId, client: &str) -> Result<()>;
    /// Writes a trial, if the last one is from before `before`.
    async fn check(
        &self,
        t: TenantId,
        client: &str,
        state: Option<&str>,
        before: Time,
        now: Time,
    ) -> Result<bool>;
    /// Whether a program says that somebody administers something in it.
    async fn administrative(&self, t: TenantId, account: Uuid) -> Result<bool>;
    /// The programs that may still have somebody who is gone.
    async fn open_deletions(&self, t: TenantId) -> Result<Vec<OpenDeletions>>;
    /// Nothing of somebody who is gone is left at the program. False: nothing was
    /// open there.
    async fn close_deletion(
        &self,
        t: TenantId,
        client: &str,
        account: Uuid,
        note: &Note,
    ) -> Result<bool>;
    /// Drops streams that nobody asked or emptied since `before`.
    async fn tidy(&self, t: TenantId, before: Time) -> Result<()>;
}

/// The use cases of streams. Which program calls is found out before.
pub struct Service {
    pub store: Arc<dyn Store>,
    pub now: Clock,
    pub new_id: Ids,
}

impl Service {
    /// What is next. None: the program has to compare first.
    pub async fn take(
        &self,
        t: TenantId,
        client: &str,
        done: &[i64],
        most: usize,
    ) -> Result<Option<Batch>> {
        let most = most.min(MOST);
        self.store.take(t, client, done, most, (self.now)()).await
    }

    pub async fn compare(&self, t: TenantId, client: &str, known: &Known) -> Result<Picture> {
        let (now, id) = ((self.now)(), (self.new_id)());
        self.store
            .compare(t, client, known, id, now - UNDER_WAY, now)
            .await
    }

    /// Opens one for a receiver that is not ours; `Kind::Exists` if there is one.
    pub async fn open(&self, t: TenantId, client: &str) -> Result<Stream> {
        let opened = self.store.open(t, client, (self.new_id)(), (self.now)());
        if !opened.await? {
            return Err(refusal(Kind::Exists, "there is a stream already"));
        }
        self.stream(t, client, None).await
    }

    /// The stream of the program; with an id only if it is this one.
    pub async fn stream(&self, t: TenantId, client: &str, id: Option<&str>) -> Result<Stream> {
        let found = self.store.stream(t, client).await?;
        found
            .filter(|s| id.is_none_or(|id| id == s.id.to_string()))
            .ok_or_else(|| refusal(Kind::NotFound, "there is no such stream"))
    }

    pub async fn close(&self, t: TenantId, client: &str, id: Option<&str>) -> Result<()> {
        self.stream(t, client, id).await?;
        self.store.close(t, client).await
    }

    /// Lets the program hear something. False: it wanted that just now.
    pub async fn check(
        &self,
        t: TenantId,
        client: &str,
        id: Option<&str>,
        state: Option<&str>,
    ) -> Result<bool> {
        self.stream(t, client, id).await?;
        let now = (self.now)();
        let before = now - TRIALS_APART;
        self.store.check(t, client, state, before, now).await
    }

    pub async fn administrative(&self, t: TenantId, account: Uuid) -> Result<bool> {
        self.store.administrative(t, account).await
    }

    pub async fn open_deletions(&self, t: TenantId) -> Result<Vec<OpenDeletions>> {
        self.store.open_deletions(t).await
    }

    /// An administrator has looked there. A program that says itself what it has
    /// is believed, and nobody else: it would name the account again.
    pub async fn close_deletion(&self, by: &Admin, client: &str, account: Uuid) -> Result<()> {
        let none = || refusal(Kind::NotFound, "nothing is open there for this account");
        let all = self.store.open_deletions(by.tenant).await?;
        let there = all.iter().find(|o| o.client == client).ok_or_else(none)?;
        if there.clearing_up == ClearingUp::Said {
            let text = "this program says itself when it has cleared up";
            return Err(refusal(Kind::Precondition, text));
        }
        let now = (self.now)();
        let mut note = by
            .origin()
            .note(now, "account.tick_off", "account", account);
        note.after = Some(format!("client:{client}"));
        let closed = self
            .store
            .close_deletion(by.tenant, client, account, &note)
            .await?;
        if closed { Ok(()) } else { Err(none()) }
    }

    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.tidy(t, (self.now)() - KEPT).await
    }
}
