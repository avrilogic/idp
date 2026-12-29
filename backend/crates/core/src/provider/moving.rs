//! Accounts that programs had themselves (docu/services.md): somebody hands
//! theirs over or takes it back, and somebody types their password in the
//! program. A program with such a request sends the person here; they say yes on
//! a page of ours, and the ID token names what they said yes to.

use super::authorize::REFERENCE;
use super::client::{Client, Proof};
use super::grant::{CODE_LENGTH, Code};
use super::request::{PUSHED_LENGTH, Prompt, REQUEST_LENGTH, Request};
use super::{Credentials, Failure, Login, Offer, Params, Problem, Service, Site, Visitor, problem};
use crate::kernel::{Duration, Error, Kind, Origin, Result, TenantId, Uuid, refusal};

/// Whoever connects two accounts has proved so lately who they are here.
pub(super) const FRESH: Duration = Duration::minutes(15);
/// Bytes of a hash that a program sends.
const MAX_HASH: usize = 512;
const MAX_NAME: usize = 200;

/// Why somebody is sent here, if not to sign in.
#[derive(Clone, Debug, PartialEq)]
pub enum Purpose {
    /// The account that they have in the program belongs to theirs here.
    Move(Moved),
    /// The program keeps it by itself again.
    Separate,
}

/// What the program says about the account. Nobody has proved any of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub email: String,
    pub name: String,
    /// It administers something there.
    pub administrative: bool,
}

impl Purpose {
    pub fn word(&self) -> &'static str {
        match self {
            Purpose::Move(_) => "move",
            Purpose::Separate => "separate",
        }
    }

    /// Only the program itself may say so: a browser could bring anything.
    pub(super) fn read(
        client: &Client,
        params: &Params,
        pushed: bool,
    ) -> std::result::Result<Option<Purpose>, Problem> {
        let Some(word) = params.get("idp_purpose")? else {
            return Ok(None);
        };
        if !pushed || client.data().proof == Proof::Nothing {
            return Err(problem(
                "invalid_request",
                "a program that proves itself has to push this",
            ));
        }
        if !client.data().may_move {
            return Err(not_allowed());
        }
        match word {
            "separate" => Ok(Some(Purpose::Separate)),
            "move" => {
                let name = params.get("move_name")?.unwrap_or_default().trim();
                Ok(Some(Purpose::Move(Moved {
                    email: params.get("move_email")?.unwrap_or_default().to_owned(),
                    name: name.chars().take(MAX_NAME).collect(),
                    administrative: params.get("move_administrative")? == Some("true"),
                })))
            }
            _ => Err(problem("invalid_request", "idp_purpose is unknown")),
        }
    }
}

fn not_allowed() -> Problem {
    problem(
        "unauthorized_client",
        "an administrator of idp has to allow this for the program first",
    )
}

/// A request that waits for a browser, for the page it is at.
#[derive(Clone, Debug, PartialEq)]
pub struct Waits {
    pub client: Client,
    /// The address that the program fills in.
    pub hint: Option<String>,
    pub purpose: Option<Purpose>,
    /// The hash of the password there, if it comes along.
    pub hash: Option<String>,
    /// Whether whoever is signed in has to do it again first.
    pub needs_sign_in: bool,
}

impl Waits {
    /// What the sign-in page fills in.
    pub fn address(&self) -> &str {
        match (&self.hint, &self.purpose) {
            (Some(hint), _) => hint,
            (None, Some(Purpose::Move(moved))) => &moved.email,
            (None, _) => "",
        }
    }
}

/// Address and password come from the program: what it asks for, checked.
pub struct Typing {
    client: Client,
    params: Params,
    request: Request,
}

impl Typing {
    pub fn client(&self) -> &Client {
        &self.client
    }
}

fn over() -> Error {
    refusal(
        Kind::NotFound,
        "this took too long; go back to the program and begin again",
    )
}

impl Service {
    /// What waits for this browser. None if it is over, or somebody else's: the
    /// page then names nobody (T13).
    pub async fn waits(&self, site: &Site, who: &Visitor, request: &str) -> Result<Option<Waits>> {
        Ok(self.waiting_for(site, who, request).await?.map(|(w, _)| w))
    }

    async fn waiting_for(
        &self,
        site: &Site,
        who: &Visitor,
        request: &str,
    ) -> Result<Option<(Waits, Vec<u8>)>> {
        let Some(token) = request.strip_prefix(REFERENCE) else {
            return Ok(None);
        };
        let (hash, browser) = (self.secrets.hash(token), self.secrets.hash(&who.browser));
        let now = (self.now)();
        let (t, until) = (site.tenant, now + REQUEST_LENGTH);
        let found = self.store.open_request(t, &hash, &browser, now, until);
        let Some(stored) = found.await? else {
            return Ok(None);
        };
        let Some(client) = self.store.client(t, &stored.client).await? else {
            return Ok(None);
        };
        let request = Request::read(&client, &stored.params, stored.pushed).ok();
        let since = stored.opened.as_ref().map_or(now, |(at, _)| *at);
        let again = |r: &Request| {
            let login = who.login.as_ref();
            login.is_none_or(|l| r.wants_sign_in(l, since, now))
        };
        let waits = Waits {
            hint: stored
                .params
                .get("login_hint")
                .ok()
                .flatten()
                .map(str::to_owned),
            needs_sign_in: request.as_ref().is_none_or(again),
            purpose: request.and_then(|r| r.purpose),
            hash: stored.hash,
            client,
        };
        Ok(Some((waits, hash)))
    }

    /// Somebody says yes to what a request is for. The next look at it gives
    /// the program its code. Returns the program and what it was.
    pub async fn agree(
        &self,
        site: &Site,
        who: &Visitor,
        request: &str,
    ) -> Result<(Client, Purpose)> {
        let found = self.waiting_for(site, who, request).await?;
        let (waits, _) = found.ok_or_else(over)?;
        let login = who.login.as_ref().filter(|_| !waits.needs_sign_in);
        let login =
            login.ok_or_else(|| refusal(Kind::Unproven, "please sign in once more for this"))?;
        self.agreed(site, who, request, login.account).await
    }

    /// The same for somebody whose account was opened for it just now.
    pub async fn agreed(
        &self,
        site: &Site,
        who: &Visitor,
        request: &str,
        account: Uuid,
    ) -> Result<(Client, Purpose)> {
        let t = site.tenant;
        let found = self.waiting_for(site, who, request).await?;
        let (waits, reference) = found.ok_or_else(over)?;
        let purpose = waits.purpose.ok_or_else(over)?;
        let origin = Origin::person(account, &who.address);
        if matches!(purpose, Purpose::Move(_)) {
            self.let_in(t, &waits.client, account, &origin).await?;
        }
        let action = match purpose {
            Purpose::Move(_) => "account.move_in",
            Purpose::Separate => "account.separate",
        };
        let mut note = origin.note((self.now)(), action, "account", account);
        note.after = Some(format!("client:{}", waits.client.data().id));
        let more = matches!(&purpose, Purpose::Move(m) if m.administrative);
        if !self
            .store
            .agree(t, &reference, (account, more), &note)
            .await?
        {
            return Err(over());
        }
        Ok((waits.client, purpose))
    }

    /// Whoever moves in has an account there already, so they may use it.
    async fn let_in(&self, t: TenantId, c: &Client, who: Uuid, by: &Origin) -> Result<()> {
        let person = self.people.person(t, who, &c.data().id).await?;
        let person = person.ok_or_else(over)?;
        if c.may_use(&person) {
            return Ok(());
        }
        self.allow(t, by, &c.data().id, who).await
    }

    /// Reads what a program asks for with an address and a password.
    pub async fn typing(
        &self,
        site: &Site,
        from: &Credentials,
        mut params: Params,
    ) -> std::result::Result<Typing, Failure> {
        let client = self.authenticate(site, from, &params).await?;
        may_type(&client)?;
        if params.get("response_type")?.is_none() {
            params
                .0
                .push(("response_type".to_owned(), "code".to_owned()));
        }
        if params.get("idp_purpose")?.is_some() {
            return Err(problem("invalid_request", "this needs the browser").into());
        }
        let (params, request) = self.checked(&client, &params)?;
        if request.prompt != Prompt::Usual || request.strength > 0 {
            let text = "prompt and acr_values need the browser";
            return Err(problem("invalid_request", text).into());
        }
        Ok(Typing {
            client,
            params,
            request,
        })
    }

    /// The code for somebody who typed the right password in the program. None:
    /// they may not use it, or something changed just now.
    pub async fn typed(
        &self,
        site: &Site,
        typing: &Typing,
        login: &Login,
        address: &str,
    ) -> Result<Option<String>> {
        let (client, now) = (&typing.client, (self.now)());
        let person = self
            .people
            .person(site.tenant, login.account, &client.data().id)
            .await?;
        if !person.is_some_and(|p| client.may_use(&p)) {
            return Ok(None);
        }
        let redirect = typing.params.get("redirect_uri").ok().flatten();
        let token = self.secrets.new_token();
        let session = self.service_session(site, client, login, now);
        let code = Code {
            hash: self.secrets.hash(&token),
            redirect: redirect.unwrap_or_default().to_owned(),
            challenge: typing.request.challenge.clone(),
            nonce: typing.request.nonce.clone(),
            scopes: typing.request.scopes.clone(),
            purpose: None,
            expires_at: now + CODE_LENGTH,
            used: false,
        };
        let origin = Origin::person(login.account, address);
        let mut note = origin.note(now, "service_session.start", "service_session", session.id);
        note.after = Some(format!("client:{}", session.client));
        let offer = Offer {
            client,
            request: None,
            session: &session,
            code: &code,
        };
        match self.store.offer(&offer, &note).await {
            Err(e) if e.kind() == Some(Kind::Conflict) => Ok(None),
            done => done.map(|()| Some(token)),
        }
    }

    /// Puts the request down, for the browser to go on with at our sign-in page.
    pub async fn typed_to_web(
        &self,
        site: &Site,
        typing: Typing,
        address: &str,
    ) -> std::result::Result<(String, Duration), Failure> {
        let mut params = typing.params;
        params.0.retain(|(name, _)| name != "login_hint");
        params.0.push(("login_hint".to_owned(), address.to_owned()));
        let kept = self.keep(site, &typing.client, (params, None), true, None);
        Ok((kept.await?, PUSHED_LENGTH))
    }

    /// Whose password somebody wants to change in a program: the account, and
    /// the session that goes on.
    pub async fn changing(
        &self,
        site: &Site,
        from: &Credentials,
        params: &Params,
    ) -> std::result::Result<(Client, Uuid, Uuid), Failure> {
        let client = self.authenticate(site, from, params).await?;
        may_type(&client)?;
        let sid = params.need("sid", "sid is missing")?;
        let none = || problem("invalid_grant", "there is no such session");
        let sid = Uuid::parse_str(sid).map_err(|_| none())?;
        let found = self.store.service_session(site.tenant, sid).await?;
        let own =
            found.filter(|s| s.live && s.client == client.data().id && (self.now)() < s.expires_at);
        let own = own.ok_or_else(none)?;
        Ok((client, own.account, own.session))
    }

    /// A request as a program pushes it: its parameters, and what they ask for.
    pub(super) fn checked(
        &self,
        client: &Client,
        params: &Params,
    ) -> std::result::Result<(Params, Request), Problem> {
        if params.get("request_uri")?.is_some() {
            return Err(problem(
                "invalid_request",
                "a pushed request has no request_uri",
            ));
        }
        let known = params.known()?;
        let redirect = known.need("redirect_uri", "redirect_uri is missing")?;
        if !client.redirects_to(redirect) {
            return Err(problem(
                "invalid_request",
                "redirect_uri is not one of this program",
            ));
        }
        let request = Request::read(client, &known, true)?;
        Ok((known, request))
    }
}

/// Such a password passes through the program, so an administrator allows it
/// for each one; and one that keeps nothing secret could be anybody.
fn may_type(client: &Client) -> std::result::Result<(), Problem> {
    match client.data().may_type && client.data().proof != Proof::Nothing {
        true => Ok(()),
        false => Err(not_allowed()),
    }
}

/// The hash that comes with a move. It is kept apart from the rest, sealed.
pub(super) fn offered_hash(params: &Params) -> std::result::Result<Option<String>, Problem> {
    let hash = params.get("move_hash")?;
    if hash.is_some_and(|h| h.len() > MAX_HASH || !h.starts_with('$')) {
        return Err(problem(
            "invalid_request",
            "move_hash is no argon2id or scrypt hash in its usual form",
        ));
    }
    Ok(hash.map(str::to_owned))
}

/// Whether a stored request may give this account its code.
pub(super) fn is_agreed(stored: Option<Uuid>, purpose: Option<&Purpose>, login: &Login) -> bool {
    purpose.is_none() || stored == Some(login.account)
}

#[cfg(test)]
mod tests {
    use super::super::client::tests::{client, new};
    use super::super::client::{Data, New, Settings};
    use super::*;

    fn params(all: &[(&str, &str)]) -> Params {
        let own = |(n, v): &(&str, &str)| ((*n).to_owned(), (*v).to_owned());
        Params(all.iter().map(own).collect())
    }

    #[test]
    fn who_may_bring_accounts() {
        let allowed = |proof, may_move| {
            let mut data: Data = client(new()).unwrap().data().clone();
            (data.proof, data.may_move) = (proof, may_move);
            Client::restore(data)
        };
        let wiki = allowed(Proof::Secret, true);
        let moving = params(&[
            ("idp_purpose", "move"),
            ("move_email", "ada@example.org"),
            ("move_name", " Ada "),
            ("move_administrative", "true"),
        ]);
        let read = |c: &Client, p: &Params, pushed| Purpose::read(c, p, pushed);
        assert_eq!(
            read(&wiki, &moving, true).unwrap(),
            Some(Purpose::Move(Moved {
                email: "ada@example.org".into(),
                name: "Ada".into(),
                administrative: true,
            }))
        );
        let away = params(&[("idp_purpose", "separate")]);
        assert_eq!(read(&wiki, &away, true).unwrap(), Some(Purpose::Separate));
        assert_eq!(read(&wiki, &params(&[]), false).unwrap(), None);
        for (c, p, pushed, code) in [
            // T25: a browser says so, not the program.
            (&wiki, &moving, false, "invalid_request"),
            (
                &allowed(Proof::Nothing, true),
                &moving,
                true,
                "invalid_request",
            ),
            (
                &allowed(Proof::Secret, false),
                &moving,
                true,
                "unauthorized_client",
            ),
            (
                &allowed(Proof::Secret, false),
                &away,
                true,
                "unauthorized_client",
            ),
            (
                &wiki,
                &params(&[("idp_purpose", "all")]),
                true,
                "invalid_request",
            ),
        ] {
            assert_eq!(read(c, p, pushed).unwrap_err().code, code, "{p:?}");
        }
    }

    #[test]
    fn neither_is_for_a_program_without_a_secret() {
        for (may_type, may_move) in [(true, false), (false, true)] {
            let plain = new();
            let settings = Settings {
                may_type,
                may_move,
                ..plain.settings
            };
            let of = |proof| New {
                proof,
                settings: settings.clone(),
                ..new()
            };
            assert!(client(of(Proof::Secret)).is_ok());
            assert!(client(of(Proof::Nothing)).is_err());
        }
    }

    #[test]
    fn hashes_have_a_form() {
        let hash = |h: &str| offered_hash(&params(&[("move_hash", h)]));
        assert_eq!(
            hash("$argon2id$v=19$x").unwrap().as_deref(),
            Some("$argon2id$v=19$x")
        );
        assert_eq!(hash("").unwrap(), None);
        assert!(hash("secret").is_err());
        assert!(hash(&format!("${}", "x".repeat(MAX_HASH))).is_err());
    }
}
