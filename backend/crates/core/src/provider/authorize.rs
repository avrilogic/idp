//! The browser arrives from a program and wants to go back with a code.

use super::client::Client;
use super::grant::{CODE_LENGTH, Code, ServiceSession};
use super::moving::{Purpose, is_agreed, offered_hash};
use super::request::{PUSHED_LENGTH, Prompt, REQUEST_LENGTH, Request};
use super::{Failure, Login, Offer, Params, Problem, Service, Site, Stored, Visitor, problem};
use crate::kernel::{Kind, Origin, Result, Time, Uuid};

/// What the reference of a stored request begins with (RFC 9126).
pub(super) const REFERENCE: &str = "urn:ietf:params:oauth:request_uri:";

/// Where the browser goes next.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Back to the program, with these parameters.
    Back(String, Vec<(&'static str, String)>),
    /// The person signs in and comes back with the request.
    SignIn(Waiting),
    /// The person opens an account, or signs in, and comes back with the request.
    SignUp(Waiting),
    /// Somebody is signed in who may not use this program.
    NotAllowed(Waiting),
    /// The person says whether they want what the request is for.
    Agree(Purpose, Waiting),
    /// To a page of idp. Whoever sent the browser is not to be trusted with an
    /// answer.
    Nowhere(Reason),
}

/// How a browser asks again for a request that is kept here.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub client: String,
    /// The `request_uri`.
    pub reference: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    UnknownProgram,
    RedirectAddress,
    /// The request is over, used, or was opened in another browser.
    RequestOver,
    Unreadable,
}

/// A request on its way, with where it stands on the server.
struct Open {
    params: Params,
    pushed: bool,
    /// The reference and its hash, if it is stored already.
    reference: Option<(String, Vec<u8>)>,
    since: Time,
    agreed: Option<Uuid>,
}

impl Service {
    /// Answers a browser at the authorization endpoint.
    pub async fn authorize(&self, site: &Site, who: &Visitor, params: Params) -> Result<Outcome> {
        let id = match params.get("client_id") {
            Ok(id) => id.unwrap_or_default(),
            Err(_) => return Ok(Outcome::Nowhere(Reason::Unreadable)),
        };
        let Some(client) = self.store.client(site.tenant, id).await? else {
            return Ok(Outcome::Nowhere(Reason::UnknownProgram));
        };
        let refused = params.get("refuse").is_ok_and(|v| v.is_some());
        let Some(mut open) = self.open(site, who, &client, params).await? else {
            return Ok(Outcome::Nowhere(Reason::RequestOver));
        };
        open.params = match open.params.known() {
            Ok(params) => params,
            Err(_) => return Ok(Outcome::Nowhere(Reason::Unreadable)),
        };
        let redirect = match open.params.get("redirect_uri") {
            Ok(Some(address)) if client.redirects_to(address) => address.to_owned(),
            _ => return Ok(Outcome::Nowhere(Reason::RedirectAddress)),
        };
        let state = open.params.get("state").ok().flatten().map(str::to_owned);
        let back = |mut answer: Vec<(&'static str, String)>| {
            answer.extend(state.clone().map(|s| ("state", s)));
            // So that a program with several providers cannot mix them up (RFC 9207).
            answer.push(("iss", site.issuer.clone()));
            Outcome::Back(redirect.clone(), answer)
        };
        let no = |p: Problem| {
            back(vec![
                ("error", p.code.to_owned()),
                ("error_description", p.text.to_owned()),
            ])
        };
        let request = match Request::read(&client, &open.params, open.pushed) {
            Ok(request) => request,
            Err(p) => return Ok(no(p)),
        };

        if refused && request.purpose.is_some() {
            return Ok(no(problem("access_denied", "the person does not want it")));
        }
        let now = (self.now)();
        let login = who
            .login
            .as_ref()
            .filter(|l| !request.wants_sign_in(l, open.since, now));
        let Some(login) = login else {
            if request.prompt == Prompt::Never {
                return Ok(no(problem("login_required", "nobody is signed in")));
            }
            let waiting = self.waiting(site, who, &client, open).await?;
            // The page asks first whether they have an account here.
            if let (Some(p @ Purpose::Move(_)), None) = (&request.purpose, &who.login) {
                return Ok(Outcome::Agree(p.clone(), waiting));
            }
            // Somebody signed in who has to do it again has an account.
            return Ok(match (request.prompt, &who.login) {
                (Prompt::Create, None) => Outcome::SignUp(waiting),
                _ => Outcome::SignIn(waiting),
            });
        };
        if let Some(p) = &request.purpose
            && !is_agreed(open.agreed, Some(p), login)
        {
            let waiting = self.waiting(site, who, &client, open).await?;
            return Ok(Outcome::Agree(p.clone(), waiting));
        }
        let person = self
            .people
            .person(site.tenant, login.account, &client.data().id)
            .await?;
        if !person.is_some_and(|p| client.may_use(&p)) {
            return Ok(if refused || request.prompt == Prompt::Never {
                no(problem(
                    "access_denied",
                    "this account may not use the program",
                ))
            } else {
                Outcome::NotAllowed(self.waiting(site, who, &client, open).await?)
            });
        }

        let token = self.secrets.new_token();
        let session = self.service_session(site, &client, login, now);
        let code = Code {
            hash: self.secrets.hash(&token),
            redirect: redirect.clone(),
            challenge: request.challenge,
            nonce: request.nonce,
            scopes: request.scopes,
            purpose: request.purpose.map(|p| p.word().to_owned()),
            expires_at: now + CODE_LENGTH,
            used: false,
        };
        let origin = Origin::person(login.account, &who.address);
        let mut note = origin.note(now, "service_session.start", "service_session", session.id);
        note.after = Some(format!("client:{}", session.client));
        let offer = Offer {
            client: &client,
            request: open.reference.as_ref().map(|(_, hash)| hash.as_slice()),
            session: &session,
            code: &code,
        };
        match self.store.offer(&offer, &note).await {
            // Signed out in another tab, or an admin changed the program.
            Err(e) if e.kind() == Some(Kind::Conflict) => Ok(Outcome::Nowhere(Reason::RequestOver)),
            done => done.map(|()| back(vec![("code", token)])),
        }
    }

    /// Finds the request that `params` name or are. None if it is over.
    async fn open(
        &self,
        site: &Site,
        who: &Visitor,
        client: &Client,
        params: Params,
    ) -> Result<Option<Open>> {
        let now = (self.now)();
        let named = match params.get("request_uri") {
            Ok(None) => {
                return Ok(Some(Open {
                    params,
                    pushed: false,
                    reference: None,
                    since: now,
                    agreed: None,
                }));
            }
            Ok(Some(uri)) => uri.to_owned(),
            Err(_) => return Ok(None),
        };
        // Addresses of programs are not fetched: only what is kept here.
        let Some(token) = named.strip_prefix(REFERENCE) else {
            return Ok(None);
        };
        let hash = self.secrets.hash(token);
        let browser = self.secrets.hash(&who.browser);
        let found = self
            .store
            .open_request(site.tenant, &hash, &browser, now, now + REQUEST_LENGTH)
            .await?;
        Ok(found
            .filter(|r| r.client == client.data().id)
            .map(|r| Open {
                params: r.params,
                pushed: r.pushed,
                reference: Some((named, hash)),
                since: r.opened.map_or(now, |(at, _)| at),
                agreed: r.agreed,
            }))
    }

    /// Puts a request down for this browser, if it is not stored yet.
    async fn waiting(
        &self,
        site: &Site,
        who: &Visitor,
        client: &Client,
        open: Open,
    ) -> Result<Waiting> {
        let reference = match open.reference {
            Some((reference, _)) => reference,
            None => {
                let opened = Some((open.since, self.secrets.hash(&who.browser)));
                self.keep(site, client, (open.params, None), false, opened)
                    .await?
            }
        };
        Ok(Waiting {
            client: client.data().id.clone(),
            reference,
        })
    }

    pub(super) async fn keep(
        &self,
        site: &Site,
        client: &Client,
        (params, hash): (Params, Option<String>),
        pushed: bool,
        opened: Option<(Time, Vec<u8>)>,
    ) -> Result<String> {
        let token = self.secrets.new_token();
        let length = match opened {
            Some(_) => REQUEST_LENGTH,
            None => PUSHED_LENGTH,
        };
        let stored = Stored {
            tenant: site.tenant,
            reference: self.secrets.hash(&token),
            client: client.data().id.clone(),
            params,
            hash,
            pushed,
            expires_at: (self.now)() + length,
            opened,
            agreed: None,
        };
        self.store.keep_request(&stored).await?;
        Ok(format!("{REFERENCE}{token}"))
    }

    /// Puts down a request that a browser brought by POST from another site.
    /// Such a request comes without cookies, so the browser opens it again
    /// with the reference. None if it names no program or cannot be read.
    pub async fn put_down(&self, site: &Site, params: Params) -> Result<Option<Waiting>> {
        let id = params.get("client_id").ok().flatten().unwrap_or_default();
        let Some(client) = self.store.client(site.tenant, id).await? else {
            return Ok(None);
        };
        let Ok(params) = params.known() else {
            return Ok(None);
        };
        let reference = self
            .keep(site, &client, (params, None), false, None)
            .await?;
        Ok(Some(Waiting {
            client: client.data().id.clone(),
            reference,
        }))
    }

    /// Takes a request from the program itself (RFC 9126). What is wrong with
    /// it, the program learns at once.
    pub(super) async fn push(
        &self,
        site: &Site,
        client: &Client,
        params: Params,
    ) -> std::result::Result<String, Failure> {
        let (known, request) = self.checked(client, &params)?;
        let hash = match request.purpose {
            Some(Purpose::Move(_)) => offered_hash(&params)?,
            _ => None,
        };
        let kept = self.keep(site, client, (known, hash), true, None);
        Ok(kept.await?)
    }

    pub(super) fn service_session(
        &self,
        site: &Site,
        client: &Client,
        login: &Login,
        now: Time,
    ) -> ServiceSession {
        ServiceSession {
            tenant: site.tenant,
            id: (self.new_id)(),
            session: login.session,
            account: login.account,
            client: client.data().id.clone(),
            live: false,
            acr: login.acr.clone(),
            amr: login.amr.clone(),
            signed_in_at: login.signed_in_at,
            created_at: now,
            expires_at: now + CODE_LENGTH,
        }
    }
}
