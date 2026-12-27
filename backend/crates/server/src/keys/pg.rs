//! Stores the signing keys. The private halves are sealed on their way in.

use std::sync::Arc;

use idp_core::kernel::{Error, Kind, Note, Result, TenantId, Uuid, async_trait, refusal};
use idp_core::keys::{self, Change, Key, Pair, Purpose, State};
use sqlx::Row;

use crate::db::Db;
use crate::seal::{Keys, Place};

pub struct Store {
    pub db: Db,
    pub keys: Arc<Keys>,
}

fn private_of(t: TenantId, key: Uuid) -> Place {
    Place {
        tenant: t,
        what: "signing_keys.private",
        row: key,
    }
}

fn state(s: State) -> &'static str {
    match s {
        State::Next => "next",
        State::Active => "active",
        State::Old => "old",
    }
}

fn to_state(s: &str) -> Result<State> {
    match s {
        "next" => Ok(State::Next),
        "active" => Ok(State::Active),
        "old" => Ok(State::Old),
        _ => Err(std::io::Error::other(format!("unknown state {s:?}")).into()),
    }
}

fn purpose(p: Purpose) -> &'static str {
    match p {
        Purpose::Tokens => "tokens",
        Purpose::Events => "events",
    }
}

fn to_purpose(s: &str) -> Result<Purpose> {
    match s {
        "tokens" => Ok(Purpose::Tokens),
        "events" => Ok(Purpose::Events),
        _ => Err(std::io::Error::other(format!("unknown purpose {s:?}")).into()),
    }
}

fn somebody_was_faster() -> Error {
    refusal(Kind::Conflict, "the keys were changed in the meantime")
}

#[async_trait]
impl keys::Store for Store {
    async fn all(&self, t: TenantId) -> Result<Vec<Key>> {
        let mut tx = self.db.tenant(t).await?;
        let rows = sqlx::query("SELECT * FROM signing_keys WHERE tenant_id = $1 ORDER BY id")
            .bind(t.0)
            .fetch_all(tx.on())
            .await?;
        rows.iter()
            .map(|row| {
                let id = row.try_get("id")?;
                let private = self.keys.open(private_of(t, id), row.try_get("private")?)?;
                Ok(Key {
                    tenant: t,
                    id,
                    purpose: to_purpose(row.try_get("purpose")?)?,
                    algorithm: crate::sign::to_algorithm(row.try_get("algorithm")?)?,
                    state: to_state(row.try_get("state")?)?,
                    changes_at: row.try_get("changes_at")?,
                    pair: Pair {
                        public: row.try_get("public")?,
                        private: String::from_utf8(private)?,
                    },
                })
            })
            .collect()
    }

    async fn change(&self, t: TenantId, changes: &[Change], notes: &[Note]) -> Result<()> {
        let mut tx = self.db.tenant(t).await?;
        for change in changes {
            let done = match change {
                Change::Add(k) => {
                    let sealed = self
                        .keys
                        .seal(private_of(t, k.id), k.pair.private.as_bytes())?;
                    sqlx::query(
                        "INSERT INTO signing_keys (tenant_id, id, purpose, algorithm, state, changes_at, public, private) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING",
                    )
                    .bind(t.0)
                    .bind(k.id)
                    .bind(purpose(k.purpose))
                    .bind(crate::sign::algorithm(k.algorithm))
                    .bind(state(k.state))
                    .bind(k.changes_at)
                    .bind(&k.pair.public)
                    .bind(sealed)
                }
                Change::Move(id, to, changes_at) => sqlx::query(
                    "UPDATE signing_keys SET state = $3, changes_at = $4 \
                     WHERE tenant_id = $1 AND id = $2 AND state <> $3",
                )
                .bind(t.0)
                .bind(id)
                .bind(state(*to))
                .bind(changes_at),
                Change::Remove(id) => {
                    sqlx::query("DELETE FROM signing_keys WHERE tenant_id = $1 AND id = $2")
                        .bind(t.0)
                        .bind(id)
                }
            };
            if done.execute(tx.on()).await?.rows_affected() == 0 {
                return Err(somebody_was_faster());
            }
        }
        for note in notes {
            tx.note(note).await?;
        }
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::{Algorithm, Duration, Time};
    use idp_core::keys::{Maker, Service};

    use super::*;
    use crate::db::testdb;

    struct Fake;

    #[async_trait]
    impl Maker for Fake {
        async fn make(&self, _: Algorithm) -> Result<Pair> {
            Ok(Pair {
                public: "public".into(),
                private: "private".into(),
            })
        }
    }

    fn at(day: i64) -> Time {
        Time::UNIX_EPOCH + Duration::days(day)
    }

    /// FR-071, FR-072: the change of keys on a real database, two tenants, and
    /// several at the same time.
    #[tokio::test]
    async fn keys_change_by_themselves() {
        testdb::with(async |db| {
            let keys = Arc::new(Keys::parse(&Keys::new_line()).unwrap());
            let service = |now| {
                Arc::new(Service {
                    store: Arc::new(Store {
                        db: db.clone(),
                        keys: keys.clone(),
                    }),
                    maker: Arc::new(Fake),
                    now,
                    new_id: Uuid::now_v7,
                })
            };
            let (a, b) = (
                testdb::tenant(&db, "a").await,
                testdb::tenant(&db, "b").await,
            );
            let states = async |s: &Service| {
                let all = s.published(a, Purpose::Tokens).await.unwrap();
                let mut all: Vec<_> = all
                    .iter()
                    .map(|k| (k.algorithm as u8, state(k.state)))
                    .collect();
                all.sort_unstable();
                all
            };

            // Everybody asks at once, and there is one key of each kind.
            let first = service(|| at(0));
            let asked = (0..8).map(|_| {
                let first = first.clone();
                tokio::spawn(async move {
                    first
                        .active(a, Purpose::Tokens, Algorithm::Es256)
                        .await
                        .map(|k| k.id)
                })
            });
            let mut ids = vec![];
            for one in asked.collect::<Vec<_>>() {
                ids.push(one.await.unwrap().unwrap());
            }
            ids.dedup();
            assert_eq!(ids.len(), 1);
            assert_eq!(states(&first).await, [(0, "active"), (1, "active")]);
            let other = first
                .active(b, Purpose::Tokens, Algorithm::Es256)
                .await
                .unwrap();
            assert_ne!(other.id, ids[0]);

            for (service, expected) in [
                (
                    service(|| at(82)),
                    [(0, "active"), (1, "active")].as_slice(),
                ),
                (
                    service(|| at(83)),
                    &[(0, "active"), (0, "next"), (1, "active"), (1, "next")],
                ),
                (
                    service(|| at(90)),
                    &[(0, "active"), (0, "old"), (1, "active"), (1, "old")],
                ),
                (service(|| at(91)), &[(0, "active"), (1, "active")]),
            ] {
                service.turn(a).await.unwrap();
                service.turn(a).await.unwrap();
                assert_eq!(states(&service).await, expected);
            }
            let now = first
                .active(a, Purpose::Tokens, Algorithm::Es256)
                .await
                .unwrap();
            assert_ne!(now.id, ids[0]);

            // The database shows no private half, and a sealed one does not
            // open in another row.
            let mut tx = db.tenant(a).await.unwrap();
            let shown: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM signing_keys WHERE position('private'::bytea IN private) > 0",
            )
            .fetch_one(tx.on())
            .await
            .unwrap();
            assert_eq!(shown, 0);
            sqlx::query(
                "UPDATE signing_keys SET private = (SELECT private FROM signing_keys LIMIT 1)",
            )
            .execute(tx.on())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert!(first.store.all(a).await.is_err());
        })
        .await;
    }
}
