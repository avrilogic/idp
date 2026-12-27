//! Signing keys: which one signs, which one is announced, which one still
//! counts. They change by themselves (docu/operations.md, "Keys"). There is no
//! cryptography here, only the clock.
//!
//! ```text
//! next ──(7 days at least)──> active ──(90 days)──> old ──(1 day)──> gone
//! ```

use std::sync::Arc;

use crate::kernel::{
    Algorithm, Clock, Duration, Ids, Kind, Note, Origin, Result, TenantId, Time, Uuid, async_trait,
};

/// How long a key signs.
pub const SIGNS: Duration = Duration::days(90);
/// How long before that everybody can fetch it.
pub const ANNOUNCED: Duration = Duration::days(7);
/// How long after that signatures of it can still be checked. The last token
/// is over long before.
pub const STAYS: Duration = Duration::days(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Next,
    Active,
    Old,
}

/// What a key signs. Each has a key set of its own, so that nothing signed for
/// one can pass as the other (FR-103).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Tokens,
    Events,
}

/// Which keys there are.
const KINDS: [(Purpose, Algorithm); 3] = [
    (Purpose::Tokens, Algorithm::Es256),
    (Purpose::Tokens, Algorithm::Rs256),
    (Purpose::Events, Algorithm::Es256),
];

/// A key pair. It has no `Debug`, so that no log can show the private half.
#[derive(Clone, PartialEq)]
pub struct Key {
    pub tenant: TenantId,
    pub id: Uuid,
    pub purpose: Purpose,
    pub algorithm: Algorithm,
    pub state: State,
    /// When the state is over.
    pub changes_at: Time,
    pub pair: Pair,
}

#[derive(Clone, PartialEq)]
pub struct Pair {
    /// As programs read it: a JSON Web Key.
    pub public: String,
    pub private: String,
}

/// What a change does with one key.
#[derive(Clone, PartialEq)]
pub enum Change {
    Add(Key),
    /// The key gets a new state until a new time.
    Move(Uuid, State, Time),
    Remove(Uuid),
}

/// Keeps the keys. Every method is one transaction.
#[async_trait]
pub trait Store: Send + Sync {
    /// All keys of a tenant, in the order they were made.
    async fn all(&self, t: TenantId) -> Result<Vec<Key>>;
    /// `Kind::Conflict` if somebody else changed them at the same time.
    async fn change(&self, t: TenantId, changes: &[Change], notes: &[Note]) -> Result<()>;
}

/// Makes key pairs. A port because it needs a library and randomness.
#[async_trait]
pub trait Maker: Send + Sync {
    async fn make(&self, algorithm: Algorithm) -> Result<Pair>;
}

pub struct Service {
    pub store: Arc<dyn Store>,
    pub maker: Arc<dyn Maker>,
    pub now: Clock,
    pub new_id: Ids,
}

/// What is to be done for the keys of one algorithm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Make(State, Time),
    Move(Uuid, State, Time),
    Remove(Uuid),
}

fn plan<'a>(keys: impl Iterator<Item = &'a Key> + Clone, now: Time) -> Vec<Step> {
    let find = |state| keys.clone().find(move |k| k.state == state);
    let old = keys.clone().filter(|k| k.state == State::Old);
    let mut steps: Vec<Step> = old
        .filter(|k| k.changes_at <= now)
        .map(|k| Step::Remove(k.id))
        .collect();
    match (find(State::Active), find(State::Next)) {
        // The first one: nobody has asked for the keys yet.
        (None, None) => steps.push(Step::Make(State::Active, now + SIGNS)),
        (active, Some(next)) if active.is_none() || next.changes_at <= now => {
            steps.extend(active.map(|k| Step::Move(k.id, State::Old, now + STAYS)));
            steps.push(Step::Move(next.id, State::Active, now + SIGNS));
        }
        // Seven days, even if the machine was off and it is late already.
        (Some(active), None) if active.changes_at <= now + ANNOUNCED => {
            steps.push(Step::Make(
                State::Next,
                active.changes_at.max(now + ANNOUNCED),
            ));
        }
        _ => {}
    }
    steps
}

impl Service {
    /// Does what is due. Runs once a minute, and for the first key as soon as
    /// somebody needs one.
    pub async fn turn(&self, t: TenantId) -> Result<()> {
        let (keys, now) = (self.store.all(t).await?, (self.now)());
        let (mut changes, mut notes) = (vec![], vec![]);
        for (purpose, algorithm) in KINDS {
            let own = |k: &&Key| (k.purpose, k.algorithm) == (purpose, algorithm);
            for step in plan(keys.iter().filter(own), now) {
                let (action, id, change) = match step {
                    Step::Make(state, changes_at) => {
                        let key = Key {
                            tenant: t,
                            id: (self.new_id)(),
                            purpose,
                            algorithm,
                            state,
                            changes_at,
                            pair: self.maker.make(algorithm).await?,
                        };
                        ("key.make", key.id, Change::Add(key))
                    }
                    Step::Move(id, state, at) => {
                        let action = match state {
                            State::Active => "key.use",
                            _ => "key.retire",
                        };
                        (action, id, Change::Move(id, state, at))
                    }
                    Step::Remove(id) => ("key.remove", id, Change::Remove(id)),
                };
                notes.push(Origin::clockwork().note(now, action, "key", id));
                changes.push(change);
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        match self.store.change(t, &changes, &notes).await {
            // Then it is done.
            Err(e) if e.kind() == Some(Kind::Conflict) => Ok(()),
            done => done,
        }
    }

    /// Replaces every key at once, because one was stolen. Nothing they have
    /// signed counts any more; sessions do not hang on signatures.
    pub async fn replace(&self, t: TenantId, by: &Origin) -> Result<()> {
        let now = (self.now)();
        let (mut changes, mut notes) = (vec![], vec![]);
        for old in self.store.all(t).await? {
            notes.push(by.note(now, "key.remove", "key", old.id));
            changes.push(Change::Remove(old.id));
        }
        for (purpose, algorithm) in KINDS {
            let key = Key {
                tenant: t,
                id: (self.new_id)(),
                purpose,
                algorithm,
                state: State::Active,
                changes_at: now + SIGNS,
                pair: self.maker.make(algorithm).await?,
            };
            notes.push(by.note(now, "key.make", "key", key.id));
            changes.push(Change::Add(key));
        }
        self.store.change(t, &changes, &notes).await
    }

    /// Every key of this kind that somebody may meet or will meet soon.
    pub async fn published(&self, t: TenantId, purpose: Purpose) -> Result<Vec<Key>> {
        let own = |mut all: Vec<Key>| {
            all.retain(|k| k.purpose == purpose);
            all
        };
        let keys = own(self.store.all(t).await?);
        if !keys.is_empty() {
            return Ok(keys);
        }
        self.turn(t).await?;
        Ok(own(self.store.all(t).await?))
    }

    /// The key that signs now.
    pub async fn active(&self, t: TenantId, purpose: Purpose, algorithm: Algorithm) -> Result<Key> {
        let keys = self.published(t, purpose).await?;
        keys.into_iter()
            .find(|k| k.state == State::Active && k.algorithm == algorithm)
            .ok_or_else(|| std::io::Error::other("there is no active signing key").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: u128, state: State, changes_at: Time) -> Key {
        Key {
            tenant: TenantId(Uuid::nil()),
            id: Uuid::from_u128(id),
            purpose: Purpose::Tokens,
            algorithm: Algorithm::Es256,
            state,
            changes_at,
            pair: Pair {
                public: String::new(),
                private: String::new(),
            },
        }
    }

    /// What the plan makes of the keys, day by day (FR-072).
    #[test]
    fn a_year_of_keys() {
        let start = Time::UNIX_EPOCH;
        let (mut keys, mut made) = (Vec::<Key>::new(), 0);
        let mut first_seen = std::collections::BTreeMap::new();
        for hour in 0..366 * 24 {
            let now = start + Duration::hours(hour);
            // No electricity while the next key was due.
            if (170 * 24..185 * 24).contains(&hour) {
                continue;
            }
            for step in plan(keys.iter(), now) {
                match step {
                    Step::Make(state, at) => {
                        made += 1;
                        keys.push(key(made, state, at));
                    }
                    Step::Move(id, state, at) => {
                        let k = keys.iter_mut().find(|k| k.id == id).unwrap();
                        (k.state, k.changes_at) = (state, at);
                    }
                    Step::Remove(id) => keys.retain(|k| k.id != id),
                }
            }
            assert!(plan(keys.iter(), now).is_empty(), "one round is enough");
            for k in &keys {
                first_seen.entry(k.id).or_insert(now);
            }
            let active: Vec<_> = keys.iter().filter(|k| k.state == State::Active).collect();
            assert_eq!(active.len(), 1, "hour {hour}");
            if active[0].id != Uuid::from_u128(1) {
                assert!(
                    now - first_seen[&active[0].id] >= ANNOUNCED,
                    "hour {hour}: a key nobody could have fetched yet signs"
                );
            }
        }
        assert_eq!(made, 5);
    }

    #[test]
    fn an_old_key_stays_for_a_day() {
        let now = Time::UNIX_EPOCH;
        let keys = [
            key(1, State::Active, now),
            key(2, State::Next, now + Duration::SECOND),
        ];
        assert_eq!(plan(keys.iter(), now), []);
        let later = now + Duration::SECOND;
        assert_eq!(
            plan(keys.iter(), later),
            [
                Step::Move(Uuid::from_u128(1), State::Old, later + STAYS),
                Step::Move(Uuid::from_u128(2), State::Active, later + SIGNS),
            ]
        );
        let old = [key(1, State::Old, now), key(2, State::Active, now + SIGNS)];
        assert_eq!(
            plan(old.iter(), now),
            [Step::Remove(Uuid::from_u128(1))],
            "and the one that signs is not touched"
        );
    }
}
