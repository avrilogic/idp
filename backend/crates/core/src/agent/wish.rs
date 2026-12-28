//! An agent asks with its own key for something that it may not do. Its owner
//! decides on their page; a wish changes nothing by itself (T32).

use super::connect::{NOT_HERE, at};
use super::key::plain;
use super::{Added, Key, News, Owner, Saved, Service, invalid, read};
use crate::kernel::{Duration, Kind, Origin, Result, TenantId, Time, Uuid, refusal};

/// So many of one key wait for an answer at most.
pub const MAX_OPEN: i64 = 20;
/// So often a key may ask in an hour, whatever the answer is (T32).
const AN_HOUR: i32 = 30;
const MAX_WHY: usize = 500;
/// A no counts for so long.
pub const NO_LENGTH: Duration = Duration::days(30);

#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub id: Uuid,
    pub key: Uuid,
    pub program: String,
    pub action: String,
    /// In the words of the agent. Nobody has checked them.
    pub why: String,
    pub asked_at: Time,
    pub refused_at: Option<Time>,
}

/// A wish that waits for an answer, in words that its owner knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub wish: Wish,
    /// The name of the key.
    pub key: String,
    pub program: String,
    pub action: String,
}

/// The program that a wish is about.
#[derive(Clone, Copy, Debug)]
pub enum About<'a> {
    Id(&'a str),
    /// Where it lies. An agent learns only this from the program itself
    /// (RFC 9728).
    Address(&'a str),
}

impl Service {
    /// Which key somebody brings.
    pub async fn holder(&self, t: TenantId, token: &str) -> Result<Option<Key>> {
        let Some((_, id)) = read(token) else {
            return Ok(None);
        };
        let hash = self.secrets.hash(token);
        self.store.holder(t, id, &hash, (self.now)()).await
    }

    /// Writes a wish down. The same one again changes nothing.
    pub async fn wish(
        &self,
        key: &Key,
        address: &str,
        (about, action, why): (About<'_>, &str, &str),
    ) -> Result<()> {
        let (k, now) = (key.data(), (self.now)());
        // Before anything is worked out for it.
        if self.store.count_wish(k.tenant, k.id, now).await? > AN_HOUR {
            let text = format!("at most {AN_HOUR} wishes an hour; ask again later");
            return Err(refusal(Kind::Exhausted, text));
        }
        if let About::Id(program) = about {
            key.check_program(program)?;
        }
        let why = plain(why);
        if why.is_empty() || why.chars().count() > MAX_WHY {
            return invalid(format!("say why, in {MAX_WHY} characters at most"));
        }
        let places = self.programs.places(k.tenant, k.owner).await?;
        let place = match about {
            About::Id(id) => places.iter().find(|p| p.id == id),
            About::Address(address) => at(&places, address),
        };
        let place = place.ok_or_else(|| refusal(Kind::NotFound, NOT_HERE.text))?;
        let program = place.id.as_str();
        key.check_program(program)?;
        let Some(wanted) = place.action(action) else {
            return Err(refusal(Kind::NotFound, "there is no such action"));
        };
        if !wanted.for_keys {
            return Err(refusal(
                Kind::Forbidden,
                "only a person can do this, never a key",
            ));
        }
        if wanted.mine && key.limit(program).is_some_and(|l| l.covers(wanted)) {
            return Err(refusal(Kind::Exists, "the key may do this already"));
        }
        let all = self.store.wishes_of(k.tenant, k.id).await?;
        let same = all
            .iter()
            .find(|w| w.program == program && w.action == action);
        match same.map(|w| w.refused_at) {
            Some(None) => return Ok(()),
            Some(Some(at)) if now - at < NO_LENGTH => {
                return Err(refusal(Kind::Forbidden, "the owner has said no to this"));
            }
            _ => {}
        }
        let wish = Wish {
            id: (self.new_id)(),
            key: k.id,
            program: program.to_owned(),
            action: action.to_owned(),
            why,
            asked_at: now,
            refused_at: None,
        };
        let by = Origin::person(k.owner, address);
        let mut note = by.note(now, "agent.wish", "account", k.owner);
        note.after = Some(format!("agent:{} {:?}; {program}: {action}", k.id, k.name));
        match self.store.add_wish(k.tenant, &wish, &note).await? {
            // One mail until somebody has looked, not one for each (M18).
            Added::First => {
                let news = News::Wishes(k.name.clone());
                self.post.tell(k.tenant, k.owner, news).await;
                Ok(())
            }
            Added::More | Added::Known => Ok(()),
            Added::TooMany => Err(refusal(
                Kind::Exhausted,
                "too many wishes wait for an answer already",
            )),
        }
    }

    /// What waits for an answer of somebody, the newest first.
    pub async fn open_wishes(&self, t: TenantId, owner: Uuid) -> Result<Vec<Open>> {
        let mut all = self.store.wishes(t, owner).await?;
        if all.is_empty() {
            return Ok(vec![]);
        }
        let keys = self.store.of_owner(t, owner).await?;
        let places = self.programs.places(t, owner).await?;
        let open = |wish: Wish| {
            let key = keys.iter().find(|k| k.data().id == wish.key)?;
            let place = places.iter().find(|p| p.id == wish.program);
            let action = place.and_then(|p| p.action(&wish.action));
            Some(Open {
                key: key.data().name.clone(),
                program: place.map_or(&wish.program, |p| &p.name).clone(),
                action: action.map_or(&wish.action, |a| &a.title).clone(),
                wish,
            })
        };
        all.sort_by_key(|w| std::cmp::Reverse((w.asked_at, w.id)));
        Ok(all.into_iter().filter_map(open).collect())
    }

    async fn wish_of(&self, owner: &Owner<'_>, id: Uuid) -> Result<Wish> {
        let (t, me) = (owner.actor.tenant, owner.actor.id);
        let found = self.store.wishes(t, me).await?.into_iter();
        let mut found = found.filter(|w| w.id == id);
        found.next().ok_or_else(gone)
    }

    /// The yes: the key may do it from now on.
    pub async fn grant(&self, owner: &Owner<'_>, id: Uuid) -> Result<()> {
        owner.check_proved()?;
        let wish = self.wish_of(owner, id).await?;
        let (mut key, places) = (
            self.owned(owner, wish.key).await?,
            self.places(owner).await?,
        );
        let (now, before) = ((self.now)(), key.words());
        key.check_open(now)?;
        key.allow(&wish.program, &wish.action, &places)?;
        let mut note = owner.note(now, "agent.change");
        (note.before, note.after) = (Some(before), Some(key.words()));
        let saved = Saved {
            key: &key,
            wish: Some(id),
        };
        self.store.save(&saved, &note).await?;
        self.tell(owner, News::Widened(key.data().name.clone()))
            .await;
        Ok(())
    }

    pub async fn refuse_wish(&self, owner: &Owner<'_>, id: Uuid) -> Result<()> {
        let wish = self.wish_of(owner, id).await?;
        let now = (self.now)();
        let mut note = owner.note(now, "agent.refuse_wish");
        note.after = Some(format!(
            "agent:{}; {}: {}",
            wish.key, wish.program, wish.action
        ));
        let t = owner.actor.tenant;
        match self.store.refuse_wish(t, id, now, &note).await? {
            true => Ok(()),
            false => Err(gone()),
        }
    }
}

fn gone() -> crate::kernel::Error {
    refusal(Kind::NotFound, "this wish is gone; load the page again")
}
