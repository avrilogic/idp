//! What programs ask for themselves, without a browser.

use super::claims;
use super::client::{Client, Known, Proof};
use super::grant::{AccessToken, SERVICE_SESSION_LENGTH, ServiceSession, TOKEN_LENGTH};
use super::request::PUSHED_LENGTH;
use super::{Claims, Failure, Params, Problem, Service, Site, Sort, Value, problem};
use crate::kernel::{By, Duration, Origin, TenantId, Time};

type Result<T> = std::result::Result<T, Failure>;

/// How long the program may take to read an ID token.
const ID_TOKEN_LENGTH: Duration = Duration::minutes(2);
/// How far ahead a program may date what it signs, its clock included.
const ASSERTION_LENGTH: Duration = Duration::minutes(10);
const JWT_BEARER: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";

/// How a program says who it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Credentials {
    /// Id and secret from the Authorization header.
    pub header: Option<(String, String)>,
    /// Where the program comes from, for the log.
    pub address: String,
}

/// The answer to a code.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub access_token: String,
    pub expires_in: Duration,
    pub id_token: String,
    pub scopes: Vec<String>,
}

/// What a program can ask for itself: its events, and what has to do with them
/// (Shared Signals, CAEP interoperability profile).
pub const OWN_SCOPES: &[&str] = &["ssf.read", "ssf.manage"];
/// To ask what somebody may do in it (AuthZEN). Never without being named: a
/// program that wants its events has no use for it.
pub const ASK_SCOPE: &str = "access.evaluate";
/// To keep a channel open over which idp asks. By name only, too: a token that
/// opens one does nothing else.
pub const CHANNEL_SCOPE: &str = "channel";
const OWN_TOKEN_LENGTH: Duration = Duration::minutes(10);

/// A token of a program, which stands for nobody but itself.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnToken {
    pub hash: Vec<u8>,
    pub client: String,
    pub scopes: Vec<String>,
    pub expires_at: Time,
}

/// What a program asks the token endpoint for.
struct Grant {
    code: String,
    redirect: Option<String>,
    verifier: Option<String>,
}

impl Grant {
    fn read(params: &Params) -> std::result::Result<Grant, Problem> {
        match params.need("grant_type", "grant_type is missing")? {
            "authorization_code" => {}
            _ => {
                return Err(problem(
                    "unsupported_grant_type",
                    "only authorization_code and client_credentials",
                ));
            }
        }
        Ok(Grant {
            code: params.need("code", "code is missing")?.to_owned(),
            redirect: params.get("redirect_uri")?.map(str::to_owned),
            verifier: params.get("code_verifier")?.map(str::to_owned),
        })
    }
}

fn wrong_client() -> Failure {
    // Never which part of it was wrong.
    problem("invalid_client", "the program did not prove who it is").into()
}

fn wrong_code() -> Failure {
    problem("invalid_grant", "the code is wrong, used or over").into()
}

impl Service {
    /// Takes a request from a program; returns its reference and how long it
    /// waits.
    pub async fn pushed(
        &self,
        site: &Site,
        from: &Credentials,
        params: Params,
    ) -> Result<(String, Duration)> {
        let client = self.authenticate(site, from, &params).await?;
        Ok((self.push(site, &client, params).await?, PUSHED_LENGTH))
    }

    /// Redeems a code, once.
    pub async fn redeem(&self, site: &Site, from: &Credentials, params: &Params) -> Result<Tokens> {
        let client = self.authenticate(site, from, params).await?;
        let grant = Grant::read(params)?;
        let t = site.tenant;
        let found = self.store.code(t, &self.secrets.hash(&grant.code)).await?;
        let (code, session) = found.ok_or_else(wrong_code)?;
        if session.client != client.data().id {
            return Err(wrong_code());
        }
        if code.used {
            return self.used_twice(&session, from).await;
        }
        let now = (self.now)();
        let shown = grant.verifier.map(|v| self.secrets.challenge(&v));
        code.check(grant.redirect.as_deref(), shown.as_deref(), now)?;
        let person = self
            .people
            .person(t, session.account, &session.client)
            .await?;
        let person = person.ok_or_else(wrong_code)?;

        let mut all = vec![
            ("iss", Value::Text(site.issuer.clone())),
            ("aud", Value::Text(client.data().id.clone())),
            ("iat", Value::Number(now.unix_timestamp())),
            (
                "exp",
                Value::Number((now + ID_TOKEN_LENGTH).unix_timestamp()),
            ),
        ];
        all.extend(code.nonce.clone().map(|n| ("nonce", Value::Text(n))));
        // A program hands an account over only if it reads this: whoever does not
        // know the purpose says nothing about it.
        all.extend(
            code.purpose
                .clone()
                .map(|p| ("idp_purpose", Value::Text(p))),
        );
        all.extend(claims::sign_in(&session).0);
        all.extend(claims::person(&person, &client, &code.scopes).0);
        // Before the code is used up: if signing fails, nothing has happened.
        let algorithm = client.data().algorithm;
        let all = Claims(all);
        let id_token = self.signer.sign(t, algorithm, Sort::Id, &all).await?;

        let access_token = self.secrets.new_token();
        let token = AccessToken {
            hash: self.secrets.hash(&access_token),
            scopes: code.scopes.clone(),
            expires_at: now + TOKEN_LENGTH,
        };
        let until = now + SERVICE_SESSION_LENGTH;
        if !self.store.redeem(&code, &session, until, &token).await? {
            return self.used_twice(&session, from).await;
        }
        Ok(Tokens {
            access_token,
            expires_in: TOKEN_LENGTH,
            id_token,
            scopes: code.scopes,
        })
    }

    /// A code that comes a second time was stolen, and nobody knows which of
    /// the two was the thief (T8).
    async fn used_twice<T>(&self, s: &ServiceSession, from: &Credentials) -> Result<T> {
        let origin = Origin::new(By::Stranger, &from.address);
        let mut note = origin.note((self.now)(), "code.reuse", "service_session", s.id);
        note.after = Some(format!("client:{}", s.client));
        self.store.end(s, &note).await?;
        Err(wrong_code())
    }

    /// Who is signed in, for the holder of an access token. None: the token is
    /// not valid (any more).
    pub async fn user_info(
        &self,
        t: TenantId,
        token: &str,
    ) -> crate::kernel::Result<Option<Claims>> {
        let Some((token, session)) = self.valid(t, token).await? else {
            return Ok(None);
        };
        let person = self
            .people
            .person(t, session.account, &session.client)
            .await?;
        let client = self.store.client(t, &session.client).await?;
        let both = person.zip(client);
        Ok(both.map(|(p, client)| claims::person(&p, &client, &token.scopes)))
    }

    async fn valid(
        &self,
        t: TenantId,
        token: &str,
    ) -> crate::kernel::Result<Option<(AccessToken, ServiceSession)>> {
        let found = self.store.token(t, &self.secrets.hash(token)).await?;
        Ok(found.filter(|(token, _)| (self.now)() < token.expires_at))
    }

    /// Tells a program about a token of its own (RFC 7662). None: it is not
    /// valid, or another program's.
    pub async fn introspect(
        &self,
        site: &Site,
        from: &Credentials,
        params: &Params,
    ) -> Result<Option<Claims>> {
        let client = self.authenticate(site, from, params).await?;
        let token = params.need("token", "token is missing")?;
        let found = self.valid(site.tenant, token).await?;
        let own = found.filter(|(_, s)| s.client == client.data().id);
        Ok(own.map(|(token, s)| {
            Claims(vec![
                ("active", Value::Flag(true)),
                ("iss", Value::Text(site.issuer.clone())),
                ("client_id", Value::Text(s.client)),
                ("sub", Value::Text(s.account.to_string())),
                ("sid", Value::Text(s.id.to_string())),
                ("scope", Value::Text(token.scopes.join(" "))),
                ("exp", Value::Number(token.expires_at.unix_timestamp())),
                ("token_type", Value::Text("Bearer".to_owned())),
            ])
        }))
    }

    /// Makes a token of the program worthless (RFC 7009). It does not say
    /// whether there was one.
    pub async fn revoke(&self, site: &Site, from: &Credentials, params: &Params) -> Result<()> {
        let client = self.authenticate(site, from, params).await?;
        let token = params.need("token", "token is missing")?;
        let hash = self.secrets.hash(token);
        let found = self.store.token(site.tenant, &hash).await?;
        if found.is_some_and(|(_, s)| s.client == client.data().id) {
            self.store.drop_token(site.tenant, &hash).await?;
        }
        Ok(())
    }

    /// Gives a program a token for itself (RFC 6749, 4.4): the text, how long it
    /// counts, and what for.
    pub async fn own_token(
        &self,
        site: &Site,
        from: &Credentials,
        params: &Params,
    ) -> Result<(String, Duration, Vec<String>)> {
        let client = self.caller(site, from, params).await?;
        let scopes: Vec<String> = match params.get("scope")? {
            Some(some) => some.split_whitespace().map(str::to_owned).collect(),
            None => OWN_SCOPES.iter().map(|s| (*s).to_owned()).collect(),
        };
        let known = |s: &String| {
            [ASK_SCOPE, CHANNEL_SCOPE].contains(&s.as_str()) || OWN_SCOPES.contains(&s.as_str())
        };
        if scopes.is_empty() || !scopes.iter().all(known) {
            let text = "a program gets ssf.read, ssf.manage, access.evaluate and channel for itself, nothing else";
            return Err(problem("invalid_scope", text).into());
        }
        let text = self.secrets.new_token();
        let token = OwnToken {
            hash: self.secrets.hash(&text),
            client,
            scopes: scopes.clone(),
            expires_at: (self.now)() + OWN_TOKEN_LENGTH,
        };
        self.store.add_own_token(site.tenant, &token).await?;
        Ok((text, OWN_TOKEN_LENGTH, scopes))
    }

    /// Which program holds this token, and what for.
    pub async fn holder(
        &self,
        t: TenantId,
        token: &str,
    ) -> crate::kernel::Result<Option<OwnToken>> {
        let found = self.store.own_token(t, &self.secrets.hash(token)).await?;
        Ok(found.filter(|o| (self.now)() < o.expires_at))
    }

    /// Which program calls, for what is not about signing in. One that keeps
    /// nothing secret gets nothing: anybody could take its name.
    pub async fn caller(&self, site: &Site, from: &Credentials, params: &Params) -> Result<String> {
        let client = self.authenticate(site, from, params).await?;
        if client.data().proof == Proof::Nothing {
            return Err(wrong_client());
        }
        Ok(client.data().id.clone())
    }

    /// Which program calls. It may prove itself in one way only, and in the
    /// one that was agreed.
    pub(super) async fn authenticate(
        &self,
        site: &Site,
        from: &Credentials,
        params: &Params,
    ) -> Result<Client> {
        let (named, secret) = (params.get("client_id")?, params.get("client_secret")?);
        let assertion = params.get("client_assertion")?;
        let ways = [from.header.is_some(), secret.is_some(), assertion.is_some()];
        if ways.iter().filter(|w| **w).count() > 1 {
            return Err(problem(
                "invalid_request",
                "the program proves itself in more than one way",
            )
            .into());
        }
        if let Some(assertion) = assertion {
            if params.get("client_assertion_type")? != Some(JWT_BEARER) {
                return Err(problem("invalid_request", "unknown client_assertion_type").into());
            }
            return self.by_assertion(site, named, assertion).await;
        }
        let (id, secret) = match &from.header {
            Some((id, secret)) => (Some(id.as_str()), Some(secret.as_str())),
            None => (named, secret),
        };
        let id = id.ok_or_else(wrong_client)?;
        if named.is_some_and(|n| n != id) {
            return Err(wrong_client());
        }
        let client = self.store.client(site.tenant, id).await?;
        let client = client.ok_or_else(wrong_client)?;
        let right = match (client.data().proof, secret) {
            (Proof::Nothing, None) => true,
            (Proof::Secret, Some(secret)) => {
                let hash = Known::Hash(self.secrets.hash(secret));
                client.data().secrets.iter().any(|s| s.known == hash)
            }
            _ => false,
        };
        if right {
            Ok(client)
        } else {
            Err(wrong_client())
        }
    }

    /// A program that signs (RFC 7523). What it signed counts for idp alone,
    /// for minutes, and once.
    async fn by_assertion(
        &self,
        site: &Site,
        named: Option<&str>,
        assertion: &str,
    ) -> Result<Client> {
        // Whose key to take is all that is read before the signature.
        let id = named.ok_or(problem("invalid_request", "client_id is missing"))?;
        let client = self.store.client(site.tenant, id).await?;
        let client = client.ok_or_else(wrong_client)?;
        let keys = client.data().secrets.iter().filter_map(|s| match &s.known {
            Known::Key(key) => Some(key.as_str()),
            Known::Hash(_) => None,
        });
        let keys: Vec<&str> = keys.collect();
        let a = self
            .signer
            .read_assertion(assertion, &keys)
            .ok_or_else(wrong_client)?;
        let now = (self.now)();
        let until = now + ASSERTION_LENGTH;
        let good = a.issuer == id
            && a.subject == id
            // The issuer and nothing else, whichever address was called (FR-045).
            && a.audience == [site.issuer.as_str()]
            && a.expires_at > now.unix_timestamp()
            && a.expires_at <= until.unix_timestamp()
            && !a.id.is_empty();
        if !good {
            return Err(wrong_client());
        }
        let once = self.secrets.hash(&format!("{id} {}", a.id));
        if !self.store.first_time(site.tenant, &once, until).await? {
            return Err(wrong_client());
        }
        Ok(client)
    }
}
