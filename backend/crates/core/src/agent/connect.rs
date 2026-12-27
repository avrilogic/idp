//! An app connects itself over OAuth 2.1, as MCP wants it
//! (specs/006-machines-and-agents/contracts/http.md). idp knows it by a document
//! at the address that is its name, and looks at that only once somebody has
//! signed in (T48). The person decides on a page of ours; then the app fetches
//! tokens, which are good at the program and never here.

use url::{Host, Url};

use super::key::{clean_name, plain};
use super::token::write;
use super::{Key, Level, Limit, News, Owner, Pair, Place, Rotated, Service, Sort, Wanted, invalid};
use crate::kernel::{Duration, Error, Kind, Origin, Result, TenantId, Time, Uuid, refusal};

/// So long somebody may think about the yes.
const REQUEST_LENGTH: Duration = Duration::minutes(15);
/// Bytes of a request at most.
const MAX_REQUEST: usize = 8 << 10;
const CODE_LENGTH: Duration = Duration::MINUTE;
const ACCESS_LENGTH: Duration = Duration::HOUR;
/// An answer gets lost, or two processes of one app fetch at once: so long an
/// old refresh token does no harm. Later it was stolen, by one of the two.
const AGAIN: Duration = Duration::seconds(30);
/// One is enough for an access token; the others are for lost answers and for
/// several processes. More is an app that runs wild.
pub const REFRESHES_AN_HOUR: i64 = 60;
const MAX_APP_NAME: usize = 60;
/// So often the document of an app is fetched for one question (T48).
const MAX_TRIES: i32 = 5;

/// What the app sends its person here with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asking {
    pub client: String,
    pub redirect: String,
    pub response_type: String,
    pub challenge: String,
    pub challenge_method: String,
    pub state: Option<String>,
    pub scope: String,
    pub resource: String,
}

/// A question that waits for a yes.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub tenant: TenantId,
    pub hash: Vec<u8>,
    /// The browser that brought it; no other one can answer (T14).
    pub browser: Vec<u8>,
    pub asking: Asking,
    /// What the document calls the app. None: nobody has read it yet, so it is
    /// not known either whether the redirect address is the app's.
    pub app: Option<String>,
    pub expires_at: Time,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub tenant: TenantId,
    pub hash: Vec<u8>,
    pub key: Uuid,
    pub redirect: String,
    pub challenge: String,
    pub expires_at: Time,
    pub used: bool,
}

/// An access token, by its hash.
#[derive(Clone, Debug, PartialEq)]
pub struct Access {
    pub hash: Vec<u8>,
    pub until: Time,
}

/// A refresh token, by its hash.
#[derive(Clone, Debug, PartialEq)]
pub struct Refresh {
    pub tenant: TenantId,
    pub hash: Vec<u8>,
    pub key: Uuid,
    pub used_at: Option<Time>,
}

/// What is wrong, in the words of the standard and for whoever writes the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub code: &'static str,
    pub text: &'static str,
}

/// Why an app gets no tokens.
#[derive(Debug)]
pub enum Failure {
    Trouble(Trouble),
    Fault(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Failure {
        Failure::Fault(e)
    }
}

const fn trouble(code: &'static str, text: &'static str) -> Trouble {
    Trouble { code, text }
}

pub(super) const NOT_HERE: Trouble = trouble(
    "invalid_target",
    "no program here that you may use and that knows keys has this address",
);
const OVER: Trouble = trouble(
    "invalid_grant",
    "this code or token does not count any more; connect again",
);

const TOO_OFTEN: Trouble = trouble(
    "slow_down",
    "too many tokens in the last hour; go on with the one that you have",
);

/// What the page says about a question.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// What the app calls itself. Anybody can write anything there.
    pub app: String,
    /// What it cannot choose: where its document is, and where the answer goes.
    pub host: String,
    pub back: String,
    /// The answer goes to a program on this computer.
    pub on_this_computer: bool,
    /// The program, or why there cannot be a yes.
    pub place: std::result::Result<Place, Trouble>,
    /// What the app asks for; the person chooses.
    pub level: Level,
    /// A name that the person has not given yet.
    pub name: String,
}

/// What a connection gets.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub access: String,
    pub access_length: Duration,
    pub refresh: String,
    /// What it may do: a level, and names of actions.
    pub scope: Vec<String>,
}

/// What an app brings for its first tokens.
#[derive(Clone, Copy, Debug)]
pub struct Redeeming<'a> {
    pub client: &'a str,
    pub code: &'a str,
    pub redirect: Option<&'a str>,
    pub verifier: &'a str,
    pub resource: Option<&'a str>,
}

impl Asking {
    fn length(&self) -> usize {
        let all = [
            &self.client,
            &self.redirect,
            &self.response_type,
            &self.challenge,
            &self.challenge_method,
            &self.scope,
            &self.resource,
        ];
        let state = self.state.as_ref().map_or(0, String::len);
        all.iter().map(|s| s.len()).sum::<usize>() + state
    }

    /// What does not need the program to be seen.
    fn trouble(&self) -> Option<Trouble> {
        if self.response_type != "code" {
            let text = "response_type must be code";
            return Some(trouble("unsupported_response_type", text));
        }
        let good = self.challenge_method == "S256" && is_challenge(&self.challenge);
        let text = "PKCE with S256 is needed: code_challenge and code_challenge_method";
        (!good).then_some(trouble("invalid_request", text))
    }

    fn level(&self) -> Level {
        match self.scope.split(' ').any(|s| s == "change") {
            true => Level::Change,
            false => Level::Read,
        }
    }

    /// The address with an answer. The issuer is always there (RFC 9207).
    fn answer(&self, issuer: &str, (name, value): (&str, &str)) -> Result<String> {
        let mut to = Url::parse(&self.redirect)?;
        {
            let mut query = to.query_pairs_mut();
            query.append_pair(name, value);
            if let Some(state) = &self.state {
                query.append_pair("state", state);
            }
            query.append_pair("iss", issuer);
        }
        Ok(to.into())
    }
}

fn is_challenge(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn is_loopback(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Whether an app may be called so: an address of its own with a path, written
/// as every reader writes it. `plain_http`: in development, `http` as well.
fn is_name(address: &str, plain_http: bool) -> bool {
    Url::parse(address).is_ok_and(|u| {
        (u.scheme() == "https" || (plain_http && u.scheme() == "http"))
            && u.as_str() == address
            && u.path() != "/"
            && u.fragment().is_none()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

/// Whether an answer may go to `asked`, by an address from the document. A
/// program on the person's computer takes whichever port is free (RFC 8252, 7.3).
fn fits(asked: &str, listed: &str) -> bool {
    let (Ok(mut asked_url), Ok(mut listed_url)) = (Url::parse(asked), Url::parse(listed)) else {
        return false;
    };
    if asked_url.fragment().is_some() {
        return false;
    }
    match asked_url.scheme() {
        "https" => asked == listed,
        "http" if is_loopback(asked_url.host()) => {
            let same = |u: &mut Url| u.set_port(None).is_ok();
            same(&mut asked_url) && same(&mut listed_url) && asked_url == listed_url
        }
        _ => false,
    }
}

/// Whether a program lies at the address that an app names.
fn lies_at(place: &Place, resource: &str) -> bool {
    Url::parse(resource).is_ok_and(|u| {
        u.fragment().is_none() && place.origins.contains(&u.origin().ascii_serialization())
    })
}

/// The program at an address. Two at one: nobody could say which of them is
/// meant.
pub(super) fn at<'a>(places: &'a [Place], resource: &str) -> Option<&'a Place> {
    let mut all = places.iter().filter(|p| lies_at(p, resource));
    all.next().filter(|_| all.next().is_none())
}

impl Service {
    /// Puts a question down for the page. None: it is no question of an app.
    pub async fn begin(
        &self,
        t: TenantId,
        browser: &str,
        asking: Asking,
    ) -> Result<Option<String>> {
        let whole = !asking.client.is_empty() && !asking.redirect.is_empty();
        if !whole || asking.length() > MAX_REQUEST {
            return Ok(None);
        }
        let reference = self.secrets.new_token();
        let request = Request {
            tenant: t,
            hash: self.secrets.hash(&reference),
            browser: self.secrets.hash(browser),
            asking,
            app: None,
            expires_at: (self.now)() + REQUEST_LENGTH,
        };
        self.store.keep_request(&request).await?;
        Ok(Some(reference))
    }

    async fn waiting(&self, t: TenantId, browser: &str, reference: &str) -> Result<Request> {
        let (hash, browser) = (self.secrets.hash(reference), self.secrets.hash(browser));
        let found = self.store.request(t, &hash, &browser, (self.now)()).await?;
        found.ok_or_else(|| {
            refusal(
                Kind::NotFound,
                "this took too long, or was answered already; begin again in the app",
            )
        })
    }

    /// Reads the document of the app: whether it exists, and gets its answers at
    /// this address.
    async fn app(&self, asking: &Asking) -> Result<String> {
        let odd = |text: &str| {
            let text = format!("the app that sent you here cannot be checked: {text}");
            refusal(Kind::Precondition, text)
        };
        if !is_name(&asking.client, self.plain_http) {
            return Err(odd("its name is no address of a document"));
        }
        let document = self.documents.fetch(&asking.client).await?;
        if document.client_id != asking.client {
            return Err(odd("its document is about another app"));
        }
        if document.auth_method.as_deref().is_some_and(|m| m != "none") {
            return Err(odd(
                "it wants to prove itself in a way that is not known here",
            ));
        }
        if !document.redirects.iter().any(|r| fits(&asking.redirect, r)) {
            return Err(odd(
                "its document does not name the address that it wants the answer at",
            ));
        }
        let name = called(&document.name.unwrap_or_default());
        Ok(if name.is_empty() {
            host(&asking.client)
        } else {
            name
        })
    }

    async fn place(
        &self,
        owner: &Owner<'_>,
        asking: &Asking,
    ) -> Result<std::result::Result<Place, Trouble>> {
        if let Some(trouble) = asking.trouble() {
            return Ok(Err(trouble));
        }
        let (t, id) = (owner.actor.tenant, owner.actor.id);
        let places = self.programs.places(t, id).await?;
        Ok(at(&places, &asking.resource).cloned().ok_or(NOT_HERE))
    }

    pub async fn look(&self, owner: &Owner<'_>, browser: &str, reference: &str) -> Result<Look> {
        let request = self.waiting(owner.actor.tenant, browser, reference).await?;
        let asking = &request.asking;
        let app = match &request.app {
            Some(app) => app.clone(),
            None => {
                if self.store.try_app(&request).await? > MAX_TRIES {
                    return Err(refusal(
                        Kind::Precondition,
                        "the document of the app could not be read; begin again in the app",
                    ));
                }
                let app = self.app(asking).await?;
                self.store.name_app(&request, &app).await?;
                app
            }
        };
        let back = Url::parse(&asking.redirect)?;
        let mine = self.mine(owner).await?;
        Ok(Look {
            name: free_name(&app, &mine),
            host: host(&asking.client),
            back: host(&asking.redirect),
            on_this_computer: is_loopback(back.host()),
            place: self.place(owner, asking).await?,
            level: asking.level(),
            app,
        })
    }

    /// The yes. Returns where the browser goes on, with a code for the app.
    pub async fn connect(
        &self,
        owner: &Owner<'_>,
        (browser, reference, issuer): (&str, &str, &str),
        wanted: Wanted,
    ) -> Result<String> {
        owner.check_proved()?;
        let t = owner.actor.tenant;
        let request = self.waiting(t, browser, reference).await?;
        let asking = &request.asking;
        if request.app.is_none() {
            return Err(refusal(Kind::Precondition, "look at the app first"));
        }
        let place = self.place(owner, asking).await?;
        let place = place.map_err(|t| refusal(Kind::Precondition, t.text))?;
        if wanted.limits.iter().any(|l| l.program != place.id) {
            return invalid("the app asked for one program only");
        }
        self.check_room(owner).await?;
        let (now, id) = ((self.now)(), (self.new_id)());
        let key = Key::new(
            (t, id, owner.actor.id),
            (true, Some(asking.client.clone())),
            wanted,
            &[place],
            now,
        )?;
        let text = self.secrets.new_token();
        let code = Code {
            tenant: t,
            hash: self.secrets.hash(&text),
            key: id,
            redirect: asking.redirect.clone(),
            challenge: asking.challenge.clone(),
            expires_at: now + CODE_LENGTH,
            used: false,
        };
        let host = host(&asking.client);
        let mut note = owner.note(now, "agent.connect");
        note.after = Some(format!("{}; from {host}", key.words()));
        self.store.connect(&request, &key, &code, &note).await?;
        let news = News::Connected(key.data().name.clone(), host);
        self.post.tell(t, owner.actor.id, news).await;
        asking.answer(issuer, ("code", &text))
    }

    /// The no, which the app hears, too.
    pub async fn refuse(
        &self,
        owner: &Owner<'_>,
        (browser, reference, issuer): (&str, &str, &str),
    ) -> Result<String> {
        let t = owner.actor.tenant;
        let request = self.waiting(t, browser, reference).await?;
        if request.app.is_none() {
            return Err(refusal(
                Kind::Precondition,
                "nobody knows whether this is the app",
            ));
        }
        let place = self.place(owner, &request.asking).await?;
        let why = place.err().map_or("access_denied", |t| t.code);
        self.store.drop_request(&request).await?;
        request.asking.answer(issuer, ("error", why))
    }

    /// The first tokens, for a code.
    pub async fn redeem(
        &self,
        t: TenantId,
        address: &str,
        r: Redeeming<'_>,
    ) -> std::result::Result<Tokens, Failure> {
        let now = (self.now)();
        let code = self.store.code(t, &self.secrets.hash(r.code)).await?;
        let code = code.ok_or(Failure::Trouble(OVER))?;
        let key = self.store.key(t, code.key).await?;
        let key = key.ok_or(Failure::Trouble(OVER))?;
        if code.used {
            // One of two who had it is not the app.
            self.cut_off(&key, address).await?;
            return Err(Failure::Trouble(OVER));
        }
        let good = now < code.expires_at
            && key.data().client.as_deref() == Some(r.client)
            && r.redirect.is_none_or(|a| a == code.redirect)
            && self.secrets.challenge(r.verifier) == code.challenge;
        if !good {
            return Err(Failure::Trouble(OVER));
        }
        self.check_resource(&key, r.resource).await?;
        let (tokens, pair) = self.tokens(&key, now);
        match self.store.redeem(&code, &pair, now).await? {
            true => Ok(tokens),
            false => Err(Failure::Trouble(OVER)),
        }
    }

    /// The next tokens. Each refresh token is for one time.
    pub async fn refresh(
        &self,
        t: TenantId,
        address: &str,
        (client, token, resource): (&str, &str, Option<&str>),
    ) -> std::result::Result<Tokens, Failure> {
        let now = (self.now)();
        let over = || Failure::Trouble(OVER);
        let old = self.store.refresh(t, &self.secrets.hash(token)).await?;
        let old = old.ok_or_else(over)?;
        let key = self.store.key(t, old.key).await?.ok_or_else(over)?;
        if key.is_over(now) || key.data().client.as_deref() != Some(client) {
            return Err(over());
        }
        if old.used_at.is_some_and(|at| now - at > AGAIN) {
            self.cut_off(&key, address).await?;
            return Err(over());
        }
        self.check_resource(&key, resource).await?;
        let (tokens, pair) = self.tokens(&key, now);
        match self.store.rotate(&old, &pair, now).await? {
            Rotated::Done => Ok(tokens),
            Rotated::Gone => Err(over()),
            Rotated::Twice => {
                self.cut_off(&key, address).await?;
                Err(over())
            }
            Rotated::TooMany => Err(Failure::Trouble(TOO_OFTEN)),
        }
    }

    /// The app is done with its connection (RFC 7009). An unknown token is no
    /// mistake: what it asks for is so already.
    pub async fn revoke(&self, t: TenantId, address: &str, token: &str) -> Result<()> {
        let hash = self.secrets.hash(token);
        let id = match super::read(token) {
            Some((Sort::Access, id)) => {
                let holder = self.store.holder(t, id, &hash, (self.now)()).await?;
                holder.map(|k| k.data().id)
            }
            Some((Sort::Refresh, _)) => self.store.refresh(t, &hash).await?.map(|r| r.key),
            _ => None,
        };
        let key = match id {
            Some(id) => self.store.key(t, id).await?,
            None => None,
        };
        if let Some(key) = key {
            let by = Origin::person(key.data().owner, address);
            let mut note = by.note((self.now)(), "agent.end", "account", key.data().owner);
            note.before = Some(key.words());
            note.after = Some("by itself".to_owned());
            self.store.end(t, key.data().id, &note).await?;
        }
        Ok(())
    }

    async fn check_resource(
        &self,
        key: &Key,
        resource: Option<&str>,
    ) -> std::result::Result<(), Failure> {
        let Some(resource) = resource else {
            return Ok(());
        };
        let k = key.data();
        let places = self.programs.places(k.tenant, k.owner).await?;
        let there = |p: &Place| key.limit(&p.id).is_some() && lies_at(p, resource);
        match places.iter().any(there) {
            true => Ok(()),
            false => Err(Failure::Trouble(NOT_HERE)),
        }
    }

    fn tokens(&self, key: &Key, now: Time) -> (Tokens, Pair) {
        let k = key.data();
        let text = |sort| write(sort, k.id, &self.secrets.new_secret());
        let (access, refresh) = (text(Sort::Access), text(Sort::Refresh));
        let until = now + ACCESS_LENGTH;
        let until = k.until.map_or(until, |end| end.min(until));
        let pair = Pair {
            access: Access {
                hash: self.secrets.hash(&access),
                until,
            },
            refresh: self.secrets.hash(&refresh),
        };
        let scope = k.limits.iter().flat_map(|l| {
            let level = match l.level {
                None => &[][..],
                Some(Level::Read) => &["read"],
                Some(Level::Change) => &["read", "change"],
            };
            let level = level.iter().map(|w| (*w).to_owned());
            level.chain(l.actions.iter().cloned())
        });
        let tokens = Tokens {
            access,
            access_length: until - now,
            refresh,
            scope: scope.collect(),
        };
        (tokens, pair)
    }

    /// Something that works once came a second time: nobody knows any more who
    /// has the connection.
    async fn cut_off(&self, key: &Key, address: &str) -> Result<()> {
        let k = key.data();
        let by = Origin::new(crate::kernel::By::Stranger, address);
        let mut note = by.note((self.now)(), "agent.reuse", "account", k.owner);
        note.before = Some(key.words());
        if self.store.end(k.tenant, k.id, &note).await? {
            let news = News::CutOff(k.name.clone());
            self.post.tell(k.tenant, k.owner, news).await;
        }
        Ok(())
    }
}

impl Key {
    /// Where its app says what it is; empty for one that was made by hand.
    pub fn app(&self) -> String {
        self.data().client.as_deref().map(host).unwrap_or_default()
    }
}

/// The host of an address, with its port if it has one.
fn host(address: &str) -> String {
    Url::parse(address).map_or(String::new(), |u| {
        let name = u.host_str().unwrap_or_default();
        u.port()
            .map_or(name.to_owned(), |port| format!("{name}:{port}"))
    })
}

/// The name out of a document. It stands between other words, and must not look
/// like them (T56).
fn called(name: &str) -> String {
    let quotes = ['"', '“', '”', '„', '‟', '«', '»', '″', '＂'];
    let odd = |c: &char| c.is_control() || quotes.contains(c);
    let name: String = plain(name).chars().filter(|c| !odd(c)).collect();
    let name: String = name.trim().chars().take(MAX_APP_NAME).collect();
    name.trim_end().to_owned()
}

/// The name of the app, with a number if there is such a key already.
fn free_name(app: &str, mine: &[Key]) -> String {
    let taken = |name: &str| {
        let mut all = mine.iter().map(|k| k.data().name.to_lowercase());
        all.any(|n| n == name.to_lowercase())
    };
    let app: String = app.chars().take(40).collect();
    let app = clean_name(&app).unwrap_or_default();
    let numbered = (2..).map(|n| format!("{app} {n}"));
    let mut names = std::iter::once(app.clone()).chain(numbered);
    names.find(|n| !taken(n)).unwrap_or_default()
}

impl Limit {
    /// All of a level, for what an app asks for.
    pub fn of(program: &str, level: Level) -> Limit {
        Limit {
            program: program.to_owned(),
            level: Some(level),
            ..Limit::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T56: the name of an app ends where ours ends it.
    #[test]
    fn what_apps_call_themselves() {
        for (name, shown) in [
            ("Claude", "Claude"),
            ("Claude\u{202e}\u{200b}\n Code", "Claude Code"),
            ("Notes“ from «google.com»\"", "Notes from google.com"),
            ("\u{2067} \"", ""),
            (&"x".repeat(80), &"x".repeat(60)),
        ] {
            assert_eq!(called(name), shown);
        }
    }

    #[test]
    fn names_of_apps() {
        for (address, good) in [
            ("https://app.example/client.json", true),
            ("https://app.example:8443/a?b", true),
            ("http://app.example/client.json", false),
            ("https://app.example", false),
            ("https://app.example/", false),
            ("https://app.example/a/../b", false),
            ("https://APP.example/client.json", false),
            ("https://app.example/client.json#x", false),
            ("https://ada:secret@app.example/client.json", false),
            ("ftp://app.example/client.json", false),
            ("my-app", false),
        ] {
            assert_eq!(is_name(address, false), good, "{address}");
        }
        assert!(is_name("http://localhost:1/client.json", true));
    }

    #[test]
    fn where_an_answer_may_go() {
        for (asked, listed, good) in [
            ("https://app.example/cb", "https://app.example/cb", true),
            (
                "https://app.example/cb?x=1",
                "https://app.example/cb",
                false,
            ),
            ("https://app.example/cb2", "https://app.example/cb", false),
            (
                "https://app.example:444/cb",
                "https://app.example/cb",
                false,
            ),
            ("http://localhost:4711/cb", "http://localhost/cb", true),
            ("http://127.0.0.1:4711/cb", "http://127.0.0.1:1/cb", true),
            ("http://[::1]:4711/cb", "http://[::1]/cb", true),
            ("http://127.0.0.1:4711/cb", "http://localhost/cb", false),
            ("http://localhost:4711/other", "http://localhost/cb", false),
            (
                "http://localhost.evil.example/cb",
                "http://localhost.evil.example/cb",
                false,
            ),
            ("http://app.example/cb", "http://app.example/cb", false),
            ("app.example:/cb", "app.example:/cb", false),
            ("javascript:alert(1)", "javascript:alert(1)", false),
        ] {
            assert_eq!(fits(asked, listed), good, "{asked} {listed}");
        }
    }

    #[test]
    fn where_a_program_lies() {
        let place = Place {
            origins: ["https://notes.example".to_owned()].into(),
            ..Place::default()
        };
        for (resource, good) in [
            ("https://notes.example", true),
            ("https://notes.example/mcp", true),
            ("https://NOTES.example/mcp", true),
            ("https://notes.example:8443/mcp", false),
            ("http://notes.example/mcp", false),
            ("https://notes.example/mcp#x", false),
            ("https://notes.example.evil.test/", false),
            ("", false),
        ] {
            assert_eq!(lies_at(&place, resource), good, "{resource}");
        }
        let there = |places: &[Place]| at(places, "https://notes.example/mcp").is_some();
        assert!(there(&[place.clone(), Place::default()]));
        assert!(!there(&[place.clone(), place]), "which one?");
    }
}
