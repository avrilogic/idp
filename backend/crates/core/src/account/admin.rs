//! What administrators do with people and groups. Whether somebody is one is
//! asked before (`act.rs`); the command line may always.

use super::model::clean_name;
use super::{Account, Ends, News, Service, State};
use crate::kernel::{By, Kind, Note, Origin, Result, TenantId, Time, Uuid, refusal};

/// So many people are shown at once; whoever has more searches.
const SHOWN: usize = 200;

/// People that belong together. Programs let groups in and are told about
/// them.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
}

/// An account in a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub username: Option<String>,
    pub state: State,
    pub admin: bool,
    pub protected: bool,
    pub groups: Vec<Uuid>,
    /// When a browser of theirs was here last; none if nobody is signed in.
    pub seen_at: Option<Time>,
}

/// Which account, and which version of it the change was made from.
pub type Read = (Uuid, i64);

/// Refuses what nobody may do to themselves. So the last administrator can
/// neither close their own account nor give the right away.
pub(super) fn not_oneself(by: &Origin, who: Uuid) -> Result<()> {
    if by.by == By::Person(who) {
        return Err(refusal(
            Kind::Precondition,
            "not to your own account: another administrator has to do this",
        ));
    }
    Ok(())
}

fn names(groups: &[Uuid]) -> Option<String> {
    let all: Vec<String> = groups.iter().map(|g| format!("group:{g}")).collect();
    Some(all.join(" ")).filter(|s| !s.is_empty())
}

impl Service {
    /// The people a search finds, and whether there are more than are shown.
    pub async fn people(&self, t: TenantId, search: &str) -> Result<(Vec<Listed>, bool)> {
        let limit = i64::try_from(SHOWN + 1)?;
        let mut found = self.store.people(t, search.trim(), limit).await?;
        let more = found.len() > SHOWN;
        found.truncate(SHOWN);
        Ok((found, more))
    }

    pub async fn person(&self, t: TenantId, id: Uuid) -> Result<Account> {
        let found = self.store.by_id(t, id).await?;
        found.ok_or_else(|| refusal(Kind::NotFound, "there is no such account"))
    }

    /// The account, if nobody changed it since it was read.
    pub(super) async fn unchanged(&self, t: TenantId, (id, version): Read) -> Result<Account> {
        let a = self.person(t, id).await?;
        if a.data().version != version {
            return Err(refusal(
                Kind::Conflict,
                "this account was changed in the meantime; load it again",
            ));
        }
        Ok(a)
    }

    pub(super) fn about(&self, by: &Origin, action: &'static str, id: Uuid) -> Note {
        by.note((self.now)(), action, "account", id)
    }

    /// Closes an account; everybody signed in with it is out at once.
    pub async fn suspend(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        not_oneself(by, id)?;
        let mut a = self.person(t, id).await?;
        let ends = a.suspend()?;
        let note = self.about(by, "account.suspend", id);
        self.store.save(&a, ends, &note).await
    }

    pub async fn resume(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let mut a = self.person(t, id).await?;
        let ends = a.resume()?;
        let note = self.about(by, "account.resume", id);
        self.store.save(&a, ends, &note).await
    }

    /// Lets a password count again that rests after too many wrong tries.
    pub async fn unlock_password(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let note = self.about(by, "password.unlock", id);
        self.store.unlock_password(t, id, &note).await
    }

    pub async fn set_username(
        &self,
        t: TenantId,
        by: &Origin,
        who: Read,
        name: &str,
    ) -> Result<()> {
        let mut a = self.unchanged(t, who).await?;
        let ends = a.set_username(name)?;
        // The log names people by their id only.
        let note = self.about(by, "account.set_username", who.0);
        self.store.save(&a, ends, &note).await
    }

    /// Puts somebody into these groups and no others. What they could use
    /// through a group alone ends with it.
    pub async fn set_groups(
        &self,
        t: TenantId,
        by: &Origin,
        who: Read,
        groups: Vec<Uuid>,
    ) -> Result<()> {
        let mut a = self.unchanged(t, who).await?;
        let mut note = self.about(by, "account.set_groups", who.0);
        note.before = names(&a.data().groups);
        let ends = a.set_groups(groups);
        note.after = names(&a.data().groups);
        self.store.save(&a, ends, &note).await
    }

    /// Gives or takes the right to administer the tenant.
    pub async fn set_admin(&self, t: TenantId, by: &Origin, who: Read, admin: bool) -> Result<()> {
        not_oneself(by, who.0)?;
        let mut a = self.unchanged(t, who).await?;
        let ends: Ends = a.set_admin(admin)?;
        let action = if admin {
            "account.give_admin"
        } else {
            "account.take_admin"
        };
        let note = self.about(by, action, who.0);
        self.store.save(&a, ends, &note).await?;
        let (to, news) = (a.confirmed_emails(), News::AdminRight(admin));
        self.post.tell(t, to, news).await;
        Ok(())
    }

    /// The groups, each with how many are in it.
    pub async fn groups(&self, t: TenantId) -> Result<Vec<(Group, i64)>> {
        self.store.groups(t).await
    }

    pub async fn add_group(&self, t: TenantId, by: &Origin, name: &str) -> Result<Group> {
        let group = Group {
            id: (self.new_id)(),
            name: clean_name(name)?,
        };
        let mut note = by.note((self.now)(), "group.add", "group", group.id);
        note.after = Some(group.name.clone());
        self.store.save_group(t, &group, &note).await?;
        Ok(group)
    }

    /// Renames a group. Programs read the name, so what they decide by it
    /// changes, too.
    pub async fn rename_group(&self, t: TenantId, by: &Origin, id: Uuid, name: &str) -> Result<()> {
        let before = self.group(t, id).await?;
        let group = Group {
            id,
            name: clean_name(name)?,
        };
        let mut note = by.note((self.now)(), "group.rename", "group", id);
        (note.before, note.after) = (Some(before.name), Some(group.name.clone()));
        self.store.save_group(t, &group, &note).await
    }

    pub async fn remove_group(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let mut note = by.note((self.now)(), "group.remove", "group", id);
        note.before = Some(self.group(t, id).await?.name);
        self.store.remove_group(t, id, &note).await
    }

    async fn group(&self, t: TenantId, id: Uuid) -> Result<Group> {
        let mut all = self.store.groups(t).await?.into_iter();
        let found = all.find(|(g, _)| g.id == id).map(|(g, _)| g);
        found.ok_or_else(|| refusal(Kind::NotFound, "this group is gone already"))
    }
}
