//! Connects programs with accounts: modules do not know each other, so the
//! small ports `provider::People`, `account::Duties` and `report::Post` are
//! kept here.

use std::sync::Arc;

use idp_core::account;
use idp_core::kernel::{Actor, Clock, Origin, Result, TenantId, Uuid, async_trait};
use idp_core::provider::{self, Person};
use idp_core::{permission, report, stream};

/// Those who reported something, and get an answer.
pub struct Reporters(pub Arc<account::Service>);

#[async_trait]
impl report::Post for Reporters {
    async fn answer(&self, to: Actor, a: &report::Answer) -> Result<()> {
        let news = account::News::Answer {
            number: a.number,
            text: a.text.clone(),
            cursor: a.cursor,
        };
        self.0.tell_person(to.tenant, to.id, news).await
    }
}

pub struct People(pub Arc<account::Service>);

#[async_trait]
impl provider::People for People {
    async fn person(&self, t: TenantId, account: Uuid, program: &str) -> Result<Option<Person>> {
        let found = self.0.by_id(t, account).await?;
        let Some(a) = found.filter(|a| a.check_open().is_ok()) else {
            return Ok(None);
        };
        let groups = match a.data().groups.is_empty() {
            true => vec![],
            false => self.0.groups(t).await?,
        };
        let groups = groups.into_iter().map(|(g, _)| (g.id, g.name));
        let own = |(id, _): &(Uuid, String)| a.data().groups.contains(id);
        Ok(Some(Person {
            id: a.data().id,
            name: a.data().name.clone(),
            username: a.data().username.clone(),
            language: a.data().language.clone(),
            email: a.email_for(program).to_owned(),
            groups: groups.filter(own).collect(),
        }))
    }

    async fn end_session(
        &self,
        t: TenantId,
        account: Uuid,
        session: Uuid,
        address: &str,
    ) -> Result<()> {
        let origin = Origin::person(account, address);
        self.0.end_session_of(t, account, session, &origin).await
    }

    async fn end_typed(
        &self,
        t: TenantId,
        account: Uuid,
        (session, client): (Uuid, &str),
        address: &str,
    ) -> Result<bool> {
        let origin = Origin::person(account, address);
        self.0
            .end_typed(t, account, (session, client), &origin)
            .await
    }
}

/// Who administers something in a program: by a role that manages there, or
/// because the program says so.
pub struct Duties {
    pub rights: Arc<permission::Service>,
    pub streams: Arc<stream::Service>,
    pub now: Clock,
}

#[async_trait]
impl account::Duties for Duties {
    async fn administrative(&self, t: TenantId, account: Uuid) -> Result<bool> {
        if self.streams.administrative(t, account).await? {
            return Ok(true);
        }
        let (state, now) = (self.rights.state(t).await?, (self.now)());
        let manages = |r: &permission::Results| {
            let program = state.program(&r.program);
            program.is_ok_and(|p| p.catalogue.manages(&r.actions, now))
        };
        Ok(state.results(&account.into(), now).iter().any(manages))
    }
}
