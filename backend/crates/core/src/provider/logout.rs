//! Signing out: a program sends the browser to do it (RP-Initiated Logout 1.0),
//! and programs hear of it (Back-Channel Logout 1.0).

use super::claims::{self, Claims, Value};
use super::{Params, Service, Site, Sort, Visit, Visitor};
use crate::kernel::{Algorithm, By, Duration, Error, Origin, Result, TenantId, Time, Uuid};

/// How long a program can take a logout token. The standard recommends two
/// minutes at most.
const TOKEN_LENGTH: Duration = Duration::minutes(2);
/// How long nobody else tells a program that is being told.
const TAKEN: Duration = Duration::minutes(5);
/// So many tries take about a day (FR-049).
const TRIES: i32 = 30;

/// A program has to hear that somebody is signed out there.
#[derive(Clone, Debug, PartialEq)]
pub struct Logout {
    /// The service session that has ended.
    pub sid: Uuid,
    pub account: Uuid,
    pub client: String,
    pub address: String,
    pub algorithm: Algorithm,
    /// How often it did not take it.
    pub tries: i32,
}

/// What came of telling one program.
#[derive(Debug)]
pub enum Told {
    /// Nobody has to be told at the moment.
    Nobody,
    Program,
    Failed {
        client: String,
        why: Error,
        /// None: it is given up.
        again: Option<Duration>,
    },
}

/// What happens to the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum Goodbye {
    /// Anybody can send a browser here, so the person is asked first.
    Ask,
    Signed(Farewell),
}

/// Where the browser goes when nobody is signed in any more.
#[derive(Clone, Debug, PartialEq)]
pub enum Farewell {
    Back(String, Option<String>),
    Here,
    /// The program named an address, but not one that is registered for it, or
    /// it did not say in a way that can be checked who it is.
    NotBack,
}

impl Service {
    /// Signs the browser out if the request names its session, or if the
    /// person has said yes. Whoever typed the password in the program has no
    /// session in this browser: then the one that is named ends, and nobody is
    /// asked.
    pub async fn sign_out(
        &self,
        site: &Site,
        who: &Visitor,
        params: &Params,
        confirmed: bool,
    ) -> Result<Goodbye> {
        let get = |name| params.get(name).ok().flatten();
        let hint = match get("id_token_hint") {
            Some(token) => self.signer.read_own(site.tenant, token).await?,
            None => None,
        };
        let hint = hint.filter(|h| h.issuer == site.issuer);
        let named = match &hint {
            Some(h) => self.store.service_session(site.tenant, h.sid).await?,
            None => None,
        };
        let typed = match &named {
            Some(s) => {
                let which = (s.session, s.client.as_str());
                let people = &self.people;
                people
                    .end_typed(site.tenant, s.account, which, &who.address)
                    .await?
            }
            None => false,
        };
        if let Some(login) = who.login.as_ref().filter(|_| !typed) {
            let named = named.is_some_and(|s| s.session == login.session);
            if !named && !confirmed {
                return Ok(Goodbye::Ask);
            }
            self.people
                .end_session(site.tenant, login.account, login.session, &who.address)
                .await?;
        }

        let client = match (hint.as_ref().map(|h| h.client.as_str()), get("client_id")) {
            (Some(a), Some(b)) if a != b => None,
            (Some(id), _) | (None, Some(id)) => self.store.client(site.tenant, id).await?,
            (None, None) => None,
        };
        Ok(Goodbye::Signed(match get("post_logout_redirect_uri") {
            Some(a) if client.is_some_and(|c| c.returns_to(a)) => {
                Farewell::Back(a.to_owned(), get("state").map(str::to_owned))
            }
            Some(_) => Farewell::NotBack,
            None => Farewell::Here,
        }))
    }
    /// Where somebody is signed in, the last first.
    pub async fn visits(&self, t: TenantId, account: Uuid) -> Result<Vec<Visit>> {
        self.store.visits(t, account).await
    }

    /// The programs that do not know yet that somebody is signed out there, and
    /// since when they are silent, if they are.
    pub async fn unheard(&self, t: TenantId, account: Uuid) -> Result<Vec<(String, Option<Time>)>> {
        let now = (self.now)();
        let all = self.store.unheard(t, account).await?.into_iter();
        Ok(all
            .map(|u| (u.silent_since(now), u.name))
            .map(|(s, n)| (n, s))
            .collect())
    }

    /// Signs somebody out at a program, below one of their browsers.
    pub async fn end_visit(
        &self,
        t: TenantId,
        origin: &Origin,
        account: Uuid,
        (session, client): (Uuid, &str),
    ) -> Result<()> {
        let mut note = origin.note((self.now)(), "visit.end", "account", account);
        note.before = Some(format!("client:{client}"));
        let visit = (session, client);
        self.store.end_visit(t, account, visit, &note).await
    }

    /// Tells the next program that somebody is signed out there. Each try has
    /// a token of its own, so a late answer to an old one harms nobody.
    pub async fn tell_next(&self, site: &Site) -> Result<Told> {
        let (t, now) = (site.tenant, (self.now)());
        let Some(l) = self.store.next_logout(t, now, now + TAKEN).await? else {
            return Ok(Told::Nobody);
        };
        let Err(why) = self.tell(site, &l).await else {
            self.store.drop_logout(t, l.sid, None).await?;
            return Ok(Told::Program);
        };
        let again = pause(l.tries);
        match again {
            Some(pause) => {
                let until = (self.now)() + pause;
                self.store.put_off_logout(t, l.sid, until).await?;
            }
            None => {
                let clockwork = Origin::new(By::Clockwork, "");
                let mut note = clockwork.note((self.now)(), "client.not_told", "client", &l.client);
                note.after = Some(format!("account:{}", l.account));
                self.store.drop_logout(t, l.sid, Some(&note)).await?;
            }
        }
        Ok(Told::Failed {
            client: l.client,
            why,
            again,
        })
    }

    async fn tell(&self, site: &Site, l: &Logout) -> Result<()> {
        let now = (self.now)();
        let mut all = vec![
            ("iss", Value::Text(site.issuer.clone())),
            ("aud", Value::Text(l.client.clone())),
            ("iat", Value::Number(now.unix_timestamp())),
            ("exp", Value::Number((now + TOKEN_LENGTH).unix_timestamp())),
            ("jti", Value::Text((self.new_id)().to_string())),
        ];
        all.extend(claims::sign_out(l).0);
        let token = self
            .signer
            .sign(site.tenant, l.algorithm, Sort::Logout, &Claims(all))
            .await?;
        self.messenger.sign_out(&l.address, &token).await
    }
}

/// How long to wait after so many failed tries before. The first two pauses
/// are for a program that is just starting; then 1, 2, 4 … minutes up to an
/// hour, for about a day.
fn pause(tries: i32) -> Option<Duration> {
    match tries {
        0 => Some(Duration::seconds(1)),
        1 => Some(Duration::seconds(5)),
        n if n < TRIES => {
            let factor = 2_i32.pow((n - 2).clamp(0, 6).unsigned_abs());
            Some((Duration::MINUTE * factor).min(Duration::HOUR))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_told_for_a_day() {
        for (tries, seconds) in [(0, 1), (1, 5), (2, 60), (3, 120), (7, 1920), (8, 3600)] {
            assert_eq!(pause(tries), Some(Duration::seconds(seconds)), "{tries}");
        }
        let all: Duration = (0..).map_while(pause).sum();
        assert!((23..25).contains(&all.whole_hours()), "{all}");
    }
}
