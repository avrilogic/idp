//! Upstreams: other services that say who somebody is, e.g. Google
//! (docu/accounts.md, "Ways to sign in"). This module asks them and decides
//! what their answer is worth. Whose account it opens, it does not know.

use std::sync::Arc;

use crate::kernel::{
    Clock, Duration, Error, Ids, Kind, Origin, Result, TenantId, Time, Uuid, async_trait, refusal,
};

/// The one that speaks for addresses (`speaks_for`).
const GOOGLE: &str = "https://accounts.google.com";
/// How far another clock may be off.
const DRIFT: Duration = Duration::minutes(1);
const MAX_CLIENT_ID: usize = 255;
const MAX_SECRET: usize = 500;
/// The standard allows 255 for a subject; names and addresses are for people.
const MAX_CLAIM: usize = 255;

/// One that tenants may use. Whoever runs idp says which there are, because idp
/// calls their addresses (T26).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    pub issuer: String,
}

/// One that a tenant uses.
#[derive(Clone, PartialEq, Eq)]
pub struct Upstream {
    pub tenant: TenantId,
    pub id: Uuid,
    pub issuer: String,
    /// What it knows the tenant by.
    pub client_id: String,
    pub client_secret: String,
}

/// What the answer is checked against. It stays here while the browser is
/// away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub upstream: Uuid,
    /// Comes back in the ID token: it is the answer to this question.
    pub nonce: String,
    /// Shows that whoever brings the code also asked (PKCE).
    pub verifier: String,
}

/// What an ID token says. Its signature is right; nothing else is checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    pub issuer: String,
    pub subject: String,
    pub audience: Vec<String>,
    /// To whom it was given, if it is meant for several.
    pub authorized: Option<String>,
    /// Seconds since 1970.
    pub expires_at: i64,
    pub nonce: Option<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    /// The company that manages the account (Google's `hd`).
    pub company: Option<String>,
    pub name: Option<String>,
}

/// Whom an upstream vouches for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// It never changes and is never given to somebody else.
    pub subject: String,
    /// What to call this account there: its address, if it has one.
    pub shown: String,
    pub name: String,
    /// An address that the upstream speaks for. It needs no code by mail.
    pub email: Option<String>,
}

/// How one that tenants may use is set up here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub known: Known,
    /// Id, client id, and how many accounts it opens.
    pub used: Option<(Uuid, String, i64)>,
}

/// Keeps the upstreams of tenants. Every method is one transaction.
#[async_trait]
pub trait Store: Send + Sync {
    /// Each with the number of accounts that are linked to it.
    async fn all(&self, t: TenantId) -> Result<Vec<(Upstream, i64)>>;
    async fn by_id(&self, t: TenantId, id: Uuid) -> Result<Option<Upstream>>;
    /// Adds it or writes it over the one with its id.
    async fn save(&self, u: &Upstream, note: &crate::kernel::Note) -> Result<()>;
    /// Removes it and every link to it.
    async fn remove(&self, t: TenantId, id: Uuid, note: &crate::kernel::Note) -> Result<()>;
}

/// Speaks OpenID Connect with an upstream.
#[async_trait]
pub trait Client: Send + Sync {
    /// Where to send the browser. `state` comes back with it.
    async fn address(
        &self,
        u: &Upstream,
        back: &str,
        state: &str,
        question: &Question,
    ) -> Result<String>;
    /// Hands in the code that the browser brought. None if it is not good;
    /// refuses if the upstream is away.
    async fn claims(
        &self,
        u: &Upstream,
        back: &str,
        question: &Question,
        code: &str,
    ) -> Result<Option<Claims>>;
}

pub struct Service {
    pub known: Vec<Known>,
    pub store: Arc<dyn Store>,
    pub client: Arc<dyn Client>,
    /// Makes what nobody can guess.
    pub new_token: fn() -> String,
    pub now: Clock,
    pub new_id: Ids,
}

impl Service {
    fn name(&self, issuer: &str) -> Option<&str> {
        let mut all = self.known.iter();
        all.find(|k| k.issuer == issuer).map(|k| k.name.as_str())
    }

    /// Those that people can sign in with: id and name.
    pub async fn usable(&self, t: TenantId) -> Result<Vec<(Uuid, String)>> {
        let all = self.store.all(t).await?;
        let named = |(u, _): (Upstream, i64)| Some((u.id, self.name(&u.issuer)?.to_owned()));
        Ok(all.into_iter().filter_map(named).collect())
    }

    /// All that the tenant could use, and how it does.
    pub async fn settings(&self, t: TenantId) -> Result<Vec<Setting>> {
        let all = self.store.all(t).await?;
        let known = self.known.iter().map(|known| {
            let mine = all.iter().find(|(u, _)| u.issuer == known.issuer);
            Setting {
                known: known.clone(),
                used: mine.map(|(u, n)| (u.id, u.client_id.clone(), *n)),
            }
        });
        Ok(known.collect())
    }

    /// Lets people sign in with it, or changes how. An empty secret keeps the
    /// one there is.
    pub async fn set(
        &self,
        t: TenantId,
        by: &Origin,
        issuer: &str,
        (client_id, secret): (&str, &str),
    ) -> Result<()> {
        if self.name(issuer).is_none() {
            return Err(refusal(Kind::NotFound, "this service is not known here"));
        }
        let all = self.store.all(t).await?;
        let before = all.into_iter().map(|(u, _)| u).find(|u| u.issuer == issuer);
        let client_id = clean(client_id, MAX_CLIENT_ID, "the client ID")?;
        let client_secret = match (secret.trim(), &before) {
            ("", Some(before)) => before.client_secret.clone(),
            (secret, _) => clean(secret, MAX_SECRET, "the client secret")?,
        };
        let new = Upstream {
            tenant: t,
            id: before.as_ref().map_or_else(self.new_id, |b| b.id),
            issuer: issuer.to_owned(),
            client_id,
            client_secret,
        };
        let mut note = by.note((self.now)(), "upstream.set", "upstream", new.id);
        note.before = before.map(|b| format!("{issuer} {}", b.client_id));
        note.after = Some(format!("{issuer} {}", new.client_id));
        self.store.save(&new, &note).await
    }

    pub async fn remove(&self, t: TenantId, by: &Origin, id: Uuid) -> Result<()> {
        let u = self.found(t, id).await?;
        let mut note = by.note((self.now)(), "upstream.remove", "upstream", id);
        note.before = Some(format!("{} {}", u.issuer, u.client_id));
        self.store.remove(t, id, &note).await
    }

    async fn found(&self, t: TenantId, id: Uuid) -> Result<Upstream> {
        let u = self.store.by_id(t, id).await?;
        let u = u.filter(|u| self.name(&u.issuer).is_some());
        u.ok_or_else(|| refusal(Kind::NotFound, "nobody can sign in with this any more"))
    }

    /// Where to send a browser to learn who sits there, and what to check the
    /// answer with.
    pub async fn ask(
        &self,
        t: TenantId,
        id: Uuid,
        back: &str,
        state: &str,
    ) -> Result<(String, Question)> {
        let u = self.found(t, id).await?;
        let question = Question {
            upstream: id,
            nonce: (self.new_token)(),
            verifier: (self.new_token)(),
        };
        let address = self.client.address(&u, back, state, &question).await?;
        Ok((address, question))
    }

    /// Who sits at the browser that came back with this code.
    pub async fn read(
        &self,
        t: TenantId,
        back: &str,
        question: &Question,
        code: &str,
    ) -> Result<Person> {
        let u = self.found(t, question.upstream).await?;
        let claims = self.client.claims(&u, back, question, code).await?;
        let claims = claims.ok_or_else(no_answer)?;
        check(&claims, &u, &question.nonce, (self.now)())?;
        Ok(person(claims))
    }
}

fn no_answer() -> Error {
    refusal(Kind::Invalid, "this sign-in did not work; please try again")
}

fn clean(s: &str, most: usize, what: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() || s.len() > most || !s.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(refusal(Kind::Invalid, format!("{what} is not right")));
    }
    Ok(s.to_owned())
}

/// Whether an ID token is meant for us, now, and for this question (OpenID
/// Connect Core, 3.1.3.7).
fn check(c: &Claims, u: &Upstream, nonce: &str, now: Time) -> Result<()> {
    // Google writes itself in two ways, and says so.
    let short = u.issuer == GOOGLE && c.issuer == GOOGLE.trim_start_matches("https://");
    let ours = c.audience.contains(&u.client_id)
        && match &c.authorized {
            Some(whom) => *whom == u.client_id,
            None => c.audience.len() == 1,
        };
    let fine = (c.issuer == u.issuer || short)
        && ours
        && c.nonce.as_deref() == Some(nonce)
        && now.unix_timestamp() < c.expires_at.saturating_add(DRIFT.whole_seconds())
        && !c.subject.is_empty()
        && c.subject.len() <= MAX_CLAIM;
    if fine { Ok(()) } else { Err(no_answer()) }
}

/// The address that an upstream speaks for, if any: it runs the mailbox
/// itself, or manages it for the company that owns the domain. That an address
/// was confirmed there at some time is not enough: it may belong to somebody
/// else today (FR-035, T9).
fn speaks_for(c: &Claims, email: &str) -> bool {
    let host = email.rsplit_once('@').map(|(_, host)| host);
    c.issuer.trim_start_matches("https://") == GOOGLE.trim_start_matches("https://")
        && match (&c.company, host) {
            (_, Some("gmail.com" | "googlemail.com")) => true,
            (Some(company), Some(host)) => c.email_verified && company.eq_ignore_ascii_case(host),
            _ => false,
        }
}

fn person(c: Claims) -> Person {
    let short = |s: &str| s.trim().chars().take(MAX_CLAIM).collect::<String>();
    let email = c.email.as_deref().map(|e| short(e).to_lowercase());
    let name = c.name.as_deref().map(short).unwrap_or_default();
    Person {
        shown: email
            .clone()
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| name.clone()),
        email: email.filter(|e| speaks_for(&c, e)),
        name,
        subject: c.subject,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn google() -> Upstream {
        Upstream {
            tenant: TenantId(Uuid::nil()),
            id: Uuid::nil(),
            issuer: GOOGLE.into(),
            client_id: "ours".into(),
            client_secret: "secret".into(),
        }
    }

    fn claims() -> Claims {
        Claims {
            issuer: GOOGLE.into(),
            subject: "1234".into(),
            audience: vec!["ours".into()],
            expires_at: 1000,
            nonce: Some("n".into()),
            ..Default::default()
        }
    }

    /// FR-034: what an ID token must say.
    #[test]
    fn only_an_answer_to_us_now() {
        type Change = fn(&mut Claims);
        let all: [(&str, bool, Change); 15] = [
            ("as it should be", true, |_| {}),
            ("Google's short name", true, |c| {
                c.issuer = "accounts.google.com".into()
            }),
            ("another issuer", false, |c| {
                c.issuer = "https://evil.test".into()
            }),
            ("without https", false, |c| {
                c.issuer = "http://accounts.google.com".into()
            }),
            ("for somebody else", false, |c| {
                c.audience = vec!["theirs".into()]
            }),
            ("for nobody", false, |c| c.audience.clear()),
            ("for several", false, |c| c.audience.push("theirs".into())),
            ("for several, given to us", true, |c| {
                c.audience.push("theirs".into());
                c.authorized = Some("ours".into());
            }),
            ("given to somebody else", false, |c| {
                c.authorized = Some("theirs".into())
            }),
            ("over", false, |c| c.expires_at = 100),
            ("just over", true, |c| c.expires_at = 471),
            ("another nonce", false, |c| c.nonce = Some("m".into())),
            ("no nonce", false, |c| c.nonce = None),
            ("no subject", false, |c| c.subject.clear()),
            ("a long subject", false, |c| c.subject = "1".repeat(256)),
        ];
        let now = Time::from_unix_timestamp(530).unwrap();
        for (name, fine, change) in all {
            let mut c = claims();
            change(&mut c);
            assert_eq!(check(&c, &google(), "n", now).is_ok(), fine, "{name}");
        }
    }

    /// FR-035: when an address needs no code by mail.
    #[test]
    fn who_speaks_for_an_address() {
        for (email, verified, company, fine) in [
            ("ada@gmail.com", true, None, true),
            ("Ada@GMail.com", false, None, true),
            ("ada@googlemail.com", true, None, true),
            ("ada@firm.test", true, Some("firm.test"), true),
            ("ada@firm.test", false, Some("firm.test"), false),
            ("ada@firm.test", true, None, false),
            ("ada@firm.test", true, Some("other.test"), false),
            ("ada@gmail.com.evil.test", true, None, false),
            ("gmail.com", true, None, false),
        ] {
            let c = Claims {
                email: Some(email.into()),
                email_verified: verified,
                company: company.map(str::to_owned),
                ..claims()
            };
            let p = person(c.clone());
            let expected = fine.then(|| email.to_lowercase());
            assert_eq!(p.email, expected, "{email} {verified} {company:?}");
            assert_eq!(p.shown, email.to_lowercase());
            // Another issuer may write what it likes.
            let issuer = "https://id.other.test".to_owned();
            assert_eq!(person(Claims { issuer, ..c }).email, None, "{email}");
        }
    }
}
