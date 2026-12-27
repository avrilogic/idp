//! A program connects itself (specs/012-pairing): an administrator makes a key
//! that works once, for one host, and the program brings it together with what
//! it says about itself and a key of its own.

use url::Url;

use super::client::{Client, is_address};
use super::{Problem, problem};
use crate::kernel::{By, Duration, Kind, Result, TenantId, Time, Uuid, refusal};

/// More open keys at once are a mistake.
pub(super) const MAX_OPEN: usize = 20;
/// How long the page may still tell what became of a key.
pub const PAIRING_KEPT: Duration = Duration::DAY;

const SHORTEST: Duration = Duration::minutes(5);
const LONGEST: Duration = Duration::days(7);
const MAX_NAME: usize = 80;
const MAX_HOST: usize = 260;
const MAX_ADDRESSES: usize = 20;
const MAX_WORD: usize = 64;

/// What became of a pairing key.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Open,
    /// This program has connected with it.
    Used(Time, String),
    Withdrawn(Time),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PairingData {
    pub tenant: TenantId,
    pub id: Uuid,
    /// What idp keeps of the key.
    pub hash: Vec<u8>,
    /// What the program shall be called, or empty: as it calls itself.
    pub name: String,
    /// All addresses that the program brings must be there. Empty: anywhere,
    /// but all at one host.
    pub host: String,
    /// The program that gets a new key by it; none: it adds one.
    pub renews: Option<String>,
    pub made_by: By,
    pub made_at: Time,
    pub ends_at: Time,
    pub state: State,
    /// When it was refused first. Only that is noted: whoever goes on trying
    /// fills no log.
    pub refused_at: Option<Time>,
}

/// What an administrator says about a new pairing key.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPairing {
    pub name: String,
    /// The address of the program, or its host alone, or empty: anywhere.
    pub host: String,
    /// A program that is there already and gets a new key.
    pub renews: Option<String>,
    pub length: Duration,
}

/// A pairing key and what became of it. It changes through its methods only.
#[derive(Clone, Debug, PartialEq)]
pub struct Pairing(PairingData);

impl Pairing {
    pub(super) fn new(
        (tenant, id, hash): (TenantId, Uuid, Vec<u8>),
        new: NewPairing,
        renewed: Option<&Client>,
        made_by: By,
        now: Time,
    ) -> Result<Pairing> {
        let invalid = |text: &str| Err(refusal(Kind::Invalid, text));
        let name = new.name.trim().to_owned();
        if name.chars().count() > MAX_NAME {
            return invalid("the name must have at most 80 characters");
        }
        if !(SHORTEST..=LONGEST).contains(&new.length) {
            return invalid("a key is open for 5 minutes at least and 7 days at most");
        }
        let host = match (renewed, new.host.trim()) {
            (Some(client), "") => hosts(client).next(),
            (None, "") => Some(String::new()),
            (_, text) => host_of(text),
        };
        let Some(host) = host else {
            return invalid("write the address of the program, like https://notes.example.org");
        };
        if renewed.is_some_and(|client| !hosts(client).any(|h| h == host)) {
            return invalid("the program has no address there; change its addresses first");
        }
        Ok(Pairing(PairingData {
            tenant,
            id,
            hash,
            name,
            host,
            renews: new.renews,
            made_by,
            made_at: now,
            ends_at: now + new.length,
            state: State::Open,
            refused_at: None,
        }))
    }

    /// For stores.
    pub fn restore(data: PairingData) -> Pairing {
        Pairing(data)
    }

    pub fn data(&self) -> &PairingData {
        &self.0
    }

    pub fn is_open(&self, now: Time) -> bool {
        self.0.state == State::Open && now < self.0.ends_at
    }

    /// Whether a program at this host may use it.
    pub(super) fn is_for(&self, host: &str) -> bool {
        self.0.host.is_empty() || self.0.host == host
    }

    pub(super) fn withdraw(&mut self, now: Time) -> Result<()> {
        if !self.is_open(now) {
            let text = "this key does not work any more anyway";
            return Err(refusal(Kind::Precondition, text));
        }
        self.0.state = State::Withdrawn(now);
        Ok(())
    }

    pub(super) fn used(&mut self, client: &str, now: Time) {
        self.0.state = State::Used(now, client.to_owned());
    }

    /// Notes that somebody was refused with it. True: for the first time.
    pub(super) fn refused(&mut self, now: Time) -> bool {
        let first = self.0.refused_at.is_none();
        self.0.refused_at.get_or_insert(now);
        first
    }
}

/// Where a program is, by its addresses for the way back.
fn hosts(client: &Client) -> impl Iterator<Item = String> {
    client.data().redirects.iter().filter_map(|a| host_of(a))
}

/// The host of an address, with its port if it is an unusual one.
pub(super) fn host_of(text: &str) -> Option<String> {
    let whole = match text.contains("://") {
        true => text.to_owned(),
        false => format!("https://{text}"),
    };
    let url = Url::parse(&whole).ok()?;
    let host = url.host_str().filter(|_| is_address(&whole))?;
    let all = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    (all.len() <= MAX_HOST).then_some(all)
}

/// The software behind a program, as it says itself. Nobody has checked it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Software {
    pub id: String,
    pub version: String,
    /// What it can do with idp's accounts: `link`, `keep`, `change_here`.
    pub accounts: Vec<String>,
}

/// What a program says when it connects itself. Everything else that it says
/// is passed over, and idp fetches nothing from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registration {
    /// What it was called when it connected, if it knows that: it asks what is
    /// registered, and is never added.
    pub client: Option<String>,
    pub name: String,
    pub redirects: Vec<String>,
    pub after_logout: Vec<String>,
    pub backchannel_logout: Option<String>,
    /// How it wants to prove itself.
    pub method: Option<String>,
    /// JSON Web Keys.
    pub keys: Vec<String>,
    pub software: Software,
}

impl Registration {
    /// Checks everything but the key, and returns the one host where the program
    /// is. The texts are for whoever builds the program; they never repeat what
    /// was sent.
    pub(super) fn check(&mut self) -> std::result::Result<String, Problem> {
        let address = |text| Err(problem("invalid_redirect_uri", text));
        let wrong = |text| Err(problem("invalid_client_metadata", text));
        let many = self.redirects.len().max(self.after_logout.len()) > MAX_ADDRESSES;
        if self.redirects.is_empty() || many {
            return address("redirect_uris: 1 to 20 addresses");
        }
        let others = self.after_logout.iter().chain(&self.backchannel_logout);
        let all: Vec<&String> = self.redirects.iter().chain(others).collect();
        if !all.iter().all(|a| is_address(a)) {
            return address(
                "each address is a whole one with https (http only for localhost), without # and without *",
            );
        }
        let mut hosts: Vec<String> = all.iter().filter_map(|a| host_of(a)).collect();
        hosts.dedup();
        let [host] = &hosts[..] else {
            return address("all addresses of a program are at one host");
        };
        if self.method.as_deref().unwrap_or("private_key_jwt") != "private_key_jwt" {
            return wrong("token_endpoint_auth_method: only private_key_jwt");
        }
        if self.name.chars().count() > MAX_NAME {
            return wrong("client_name: at most 80 characters");
        }
        let word = |s: &str| s.len() <= MAX_WORD && !s.contains(char::is_control);
        if !word(&self.software.id) || !word(&self.software.version) {
            return wrong("software_id and software_version: at most 64 characters");
        }
        let known = ["link", "keep", "change_here"];
        let told = &mut self.software.accounts;
        told.retain(|a| known.contains(&a.as_str()));
        told.sort();
        told.dedup();
        Ok(host.clone())
    }
}

/// An id out of a name: small letters, digits and `-`.
pub(super) fn id_from(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'a'..='z' | '0'..='9' => c.to_string(),
            'ä' => "ae".to_owned(),
            'ö' => "oe".to_owned(),
            'ü' => "ue".to_owned(),
            'ß' => "ss".to_owned(),
            _ if id.is_empty() || id.ends_with('-') => continue,
            _ => "-".to_owned(),
        };
        id += &plain;
    }
    // Room for a number, if it is taken.
    id.truncate(56);
    id.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::client::tests::{client, new as program};

    fn at(minutes: i64) -> Time {
        Time::UNIX_EPOCH + Duration::minutes(minutes)
    }

    fn new() -> NewPairing {
        NewPairing {
            name: " Notes ".into(),
            host: "notes.example.test".into(),
            renews: None,
            length: Duration::HOUR,
        }
    }

    fn made(new: NewPairing, renewed: Option<&Client>) -> Result<Pairing> {
        let id = (TenantId(Uuid::nil()), Uuid::nil(), vec![1]);
        Pairing::new(id, new, renewed, By::Command, at(0))
    }

    #[test]
    fn a_key_works_once_and_for_a_while() {
        let open = made(new(), None).unwrap();
        assert_eq!(open.data().name, "Notes");
        assert!(open.is_open(at(59)) && !open.is_open(at(60)));

        let mut used = open.clone();
        used.used("notes", at(1));
        assert!(!used.is_open(at(2)) && used.withdraw(at(2)).is_err());
        let mut withdrawn = open.clone();
        withdrawn.withdraw(at(1)).unwrap();
        assert!(!withdrawn.is_open(at(2)) && withdrawn.withdraw(at(2)).is_err());
        assert!(open.clone().withdraw(at(60)).is_err(), "over anyway");

        let mut tried = open;
        assert!(tried.refused(at(1)) && !tried.refused(at(2)));
        assert_eq!(tried.data().refused_at, Some(at(1)));
        assert!(tried.is_open(at(2)), "a mistake does not use it up");
    }

    #[test]
    fn for_which_host() {
        for (text, host) in [
            ("notes.example.test", "notes.example.test"),
            (" https://Notes.example.test/welcome ", "notes.example.test"),
            ("notes.example.test:8443", "notes.example.test:8443"),
            ("https://notes.example.test:443", "notes.example.test"),
            ("http://localhost:5173", "localhost:5173"),
            ("localhost", "localhost"),
            (" ", ""),
        ] {
            let host_text = NewPairing {
                host: text.into(),
                ..new()
            };
            assert_eq!(made(host_text, None).unwrap().data().host, host, "{text}");
        }
        for text in [
            "http://notes.example.test",
            "a b",
            "*.example.test",
            "a@b.test",
        ] {
            let bad = NewPairing {
                host: text.into(),
                ..new()
            };
            assert!(made(bad, None).is_err(), "{text}");
        }
        for minutes in [4, 7 * 24 * 60 + 1] {
            let bad = NewPairing {
                length: Duration::minutes(minutes),
                ..new()
            };
            assert!(made(bad, None).is_err(), "{minutes} minutes");
        }
    }

    #[test]
    fn a_program_is_renewed_where_it_is() {
        let wiki = client(program()).unwrap();
        let renew = |host: &str| {
            let renews = Some("wiki".into());
            let host = host.into();
            made(
                NewPairing {
                    host,
                    renews,
                    ..new()
                },
                Some(&wiki),
            )
        };
        assert_eq!(renew("").unwrap().data().host, "wiki.example.test");
        assert!(renew("wiki.example.test").is_ok());
        assert!(renew("evil.example.test").is_err());
        let there = renew("").unwrap();
        assert!(there.is_for("wiki.example.test") && !there.is_for("evil.example.test"));
        let host = String::new();
        let anywhere = made(NewPairing { host, ..new() }, None).unwrap();
        assert!(anywhere.is_for("evil.example.test"));
    }

    fn registration() -> Registration {
        let at = |path: &str| format!("https://notes.example.test{path}");
        Registration {
            name: "Field Notes".into(),
            redirects: vec![at("/back")],
            after_logout: vec![at("/")],
            backchannel_logout: Some(at("/out")),
            keys: vec!["{}".into()],
            ..Registration::default()
        }
    }

    #[test]
    fn what_a_program_may_say() {
        let mut good = registration();
        good.method = Some("private_key_jwt".into());
        good.software.accounts = ["keep", "rule", "link", "keep"].map(Into::into).to_vec();
        assert_eq!(good.check().unwrap(), "notes.example.test");
        assert_eq!(good.software.accounts, ["keep", "link"]);

        type Change = fn(&mut Registration);
        let address = "invalid_redirect_uri";
        let other = "invalid_client_metadata";
        let bad: [(&str, &str, Change); 11] = [
            ("no address", address, |r| r.redirects.clear()),
            ("too many", address, |r| {
                r.redirects = vec![r.redirects[0].clone(); 21];
            }),
            ("in the clear", address, |r| {
                r.redirects[0] = "http://notes.example.test/back".into();
            }),
            ("a wildcard", address, |r| {
                r.redirects[0] = "https://*.example.test/back".into();
            }),
            ("two hosts", address, |r| {
                r.redirects.push("https://evil.test/back".into());
            }),
            ("another port", address, |r| {
                r.redirects
                    .push("https://notes.example.test:8443/back".into());
            }),
            ("another host after signing out", address, |r| {
                r.after_logout = vec!["https://evil.test/".into()];
            }),
            ("another host that hears of signing out", address, |r| {
                r.backchannel_logout = Some("https://evil.test/".into());
            }),
            ("with a secret", other, |r| {
                r.method = Some("client_secret_basic".into());
            }),
            ("a long name", other, |r| r.name = "n".repeat(81)),
            ("a version with a line break", other, |r| {
                r.software.version = "1\n2".into();
            }),
        ];
        for (what, code, change) in bad {
            let mut r = registration();
            change(&mut r);
            let problem = r.check().unwrap_err();
            assert_eq!(problem.code, code, "{what}");
            assert!(!problem.text.contains("evil"), "{what}");
        }
    }

    #[test]
    fn ids() {
        for (name, id) in [
            ("Field Notes", "field-notes"),
            ("  Größe & Maß 2 ", "groesse-mass-2"),
            ("field_notes", "field-notes"),
            ("notes.example.test:8443", "notes-example-test-8443"),
            ("日本", ""),
        ] {
            assert_eq!(id_from(name), id, "{name}");
        }
        assert_eq!(id_from(&"n".repeat(80)).len(), 56);
    }
}
