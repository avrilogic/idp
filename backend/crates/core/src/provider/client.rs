use url::{Host, Url};

use super::{Person, Registration, Software};
use crate::kernel::{Algorithm, Kind, Result, TenantId, Time, Uuid, refusal};

const MAX_NAME: usize = 80;
const MAX_ID: usize = 64;
const MAX_ADDRESSES: usize = 20;
const MAX_ADDRESS: usize = 500;
const MAX_ICON: usize = 40;

/// How a program proves that it is itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proof {
    /// It cannot keep a secret, because it runs at its users'. PKCE alone.
    Nothing,
    Secret,
    /// It signs with a key of its own; idp knows the public half.
    Key,
}

/// What idp keeps to check it.
#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    Hash(Vec<u8>),
    /// A JSON Web Key.
    Key(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Secret {
    pub id: Uuid,
    pub known: Known,
    pub created_at: Time,
}

/// What a program consists of.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub tenant: TenantId,
    pub id: String,
    /// Counts the changes. A store saves only what follows on what it has.
    pub version: i64,
    pub name: String,
    /// The name of a picture that the web app has, or empty.
    pub icon: String,
    /// Where it may get its answers. Compared letter by letter (T7).
    pub redirects: Vec<String>,
    /// Where people may go after signing out.
    pub after_logout: Vec<String>,
    /// Where it hears that somebody is signed out there, if it can.
    pub backchannel_logout: Option<String>,
    pub everybody: bool,
    /// Who may use it, unless everybody may.
    pub allowed: Vec<Uuid>,
    /// The groups that may, too. The program is told which of them somebody is
    /// in, and about no others.
    pub groups: Vec<Uuid>,
    /// Who has a role in it, and so may use it as well. That is changed where
    /// roles are given; a store only reads it.
    pub by_role: Access,
    pub algorithm: Algorithm,
    pub proof: Proof,
    /// For old software that does not know PKCE.
    pub pkce_optional: bool,
    /// People may type address and password of idp in it.
    pub may_type: bool,
    /// It may bring accounts that it had itself, and take them back.
    pub may_move: bool,
    /// Two may be valid, so that one can be changed without a gap.
    pub secrets: Vec<Secret>,
    pub created_at: Time,
    /// What it said about itself when it connected itself.
    pub software: Software,
    /// When it connected itself last. None: somebody carried a secret or a key.
    pub connected_at: Option<Time>,
    /// When somebody signed in there first after that. Until then nobody knows
    /// whether it works. A store writes it.
    pub proved_at: Option<Time>,
}

/// What an admin says about a new program.
#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub id: String,
    pub settings: Settings,
    pub proof: Proof,
    pub everybody: bool,
}

/// What an admin can change about it later.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    pub icon: String,
    pub redirects: Vec<String>,
    pub after_logout: Vec<String>,
    pub backchannel_logout: Option<String>,
    pub algorithm: Algorithm,
    pub pkce_optional: bool,
    pub may_type: bool,
    pub may_move: bool,
}

/// Who may use a program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub everybody: bool,
    pub people: Vec<Uuid>,
    pub groups: Vec<Uuid>,
}

impl Settings {
    fn cleaned(self, proof: Proof) -> Result<Settings> {
        let name = self.name.trim().to_owned();
        if !(1..=MAX_NAME).contains(&name.chars().count()) {
            return invalid(format!("the name must have 1 to {MAX_NAME} characters"));
        }
        let letters = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if self.icon.len() > MAX_ICON || !self.icon.bytes().all(letters) {
            return invalid("choose one of the icons, or none".to_owned());
        }
        if self.redirects.is_empty() {
            return invalid("the program needs at least one redirect address".to_owned());
        }
        if self.pkce_optional && proof != Proof::Secret {
            return invalid("only a program with a secret can do without PKCE".to_owned());
        }
        if (self.may_type || self.may_move) && proof == Proof::Nothing {
            return invalid("this needs a program that proves itself".to_owned());
        }
        Ok(Settings {
            name,
            redirects: clean_addresses(self.redirects)?,
            after_logout: clean_addresses(self.after_logout)?,
            backchannel_logout: self.backchannel_logout.map(clean_address).transpose()?,
            ..self
        })
    }
}

/// A program people can sign in to. It changes through its methods only.
#[derive(Clone, Debug, PartialEq)]
pub struct Client(Data);

impl Client {
    pub(super) fn new(
        tenant: TenantId,
        new: New,
        secret: Option<Secret>,
        now: Time,
    ) -> Result<Client> {
        let letters = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b);
        if !(1..=MAX_ID).contains(&new.id.len()) || !new.id.bytes().all(letters) {
            return invalid(format!(
                "the id must have 1 to {MAX_ID} characters out of a-z, 0-9, - _ and ."
            ));
        }
        let settings = new.settings.cleaned(new.proof)?;
        if secret.is_some() != (new.proof != Proof::Nothing) {
            return invalid("a secret or a key belongs to a program that has one".to_owned());
        }
        Ok(Client(Data {
            tenant,
            id: new.id,
            version: 1,
            name: settings.name,
            icon: settings.icon,
            redirects: settings.redirects,
            after_logout: settings.after_logout,
            backchannel_logout: settings.backchannel_logout,
            everybody: new.everybody,
            allowed: vec![],
            groups: vec![],
            by_role: Access::default(),
            algorithm: settings.algorithm,
            proof: new.proof,
            pkce_optional: settings.pkce_optional,
            may_type: settings.may_type,
            may_move: settings.may_move,
            secrets: secret.into_iter().collect(),
            created_at: now,
            software: Software::default(),
            connected_at: None,
            proved_at: None,
        }))
    }

    /// Notes that it connected itself.
    pub(super) fn connected(&mut self, software: Software, now: Time) {
        self.0.software = software;
        self.0.connected_at = Some(now);
        self.0.proved_at = None;
    }

    /// It connects itself anew: its new key counts and nothing that it had
    /// before. What else is set stays, and addresses only come on top.
    pub(super) fn renew(&mut self, key: Secret, told: Registration) -> Result<()> {
        let now = key.created_at;
        let more = |all: &[String], new: Vec<String>| {
            let mut all = all.to_vec();
            for a in new {
                if !all.contains(&a) {
                    all.push(a);
                }
            }
            all
        };
        let c = &self.0;
        let settings = Settings {
            name: c.name.clone(),
            icon: c.icon.clone(),
            redirects: more(&c.redirects, told.redirects),
            after_logout: more(&c.after_logout, told.after_logout),
            backchannel_logout: told.backchannel_logout.or(c.backchannel_logout.clone()),
            algorithm: c.algorithm,
            pkce_optional: false,
            may_type: c.may_type,
            may_move: c.may_move,
        };
        let settings = settings.cleaned(Proof::Key)?;
        self.0.proof = Proof::Key;
        self.0.secrets = vec![key];
        self.change(settings)?; // counts the version
        self.connected(told.software, now);
        Ok(())
    }

    /// For stores.
    pub fn restore(data: Data) -> Client {
        Client(data)
    }

    pub fn data(&self) -> &Data {
        &self.0
    }

    pub fn may_use(&self, p: &Person) -> bool {
        let c = &self.0;
        let by_role = |(id, _): &(Uuid, String)| c.by_role.groups.contains(id);
        c.everybody
            || c.by_role.everybody
            || c.allowed.contains(&p.id)
            || c.by_role.people.contains(&p.id)
            || self.groups_of(p).next().is_some()
            || p.groups.iter().any(by_role)
    }

    /// The groups of somebody that the program may know.
    pub(super) fn groups_of<'a>(&'a self, p: &'a Person) -> impl Iterator<Item = &'a str> {
        let theirs = p.groups.iter().filter(|(id, _)| self.0.groups.contains(id));
        theirs.map(|(_, name)| name.as_str())
    }

    /// Takes other settings; id, secrets and who may use it stay.
    pub(super) fn change(&mut self, new: Settings) -> Result<()> {
        let new = new.cleaned(self.0.proof)?;
        self.0.name = new.name;
        self.0.icon = new.icon;
        self.0.redirects = new.redirects;
        self.0.after_logout = new.after_logout;
        self.0.backchannel_logout = new.backchannel_logout;
        self.0.algorithm = new.algorithm;
        self.0.pkce_optional = new.pkce_optional;
        self.0.may_type = new.may_type;
        self.0.may_move = new.may_move;
        self.0.version += 1;
        Ok(())
    }

    /// Says who may use it.
    pub(super) fn set_access(&mut self, access: Access) {
        let sorted = |mut all: Vec<Uuid>| {
            all.sort();
            all.dedup();
            all
        };
        self.0.everybody = access.everybody;
        self.0.allowed = sorted(access.people);
        self.0.groups = sorted(access.groups);
        self.0.version += 1;
    }

    pub(super) fn redirects_to(&self, address: &str) -> bool {
        self.0.redirects.iter().any(|a| a == address)
    }

    pub(super) fn returns_to(&self, address: &str) -> bool {
        self.0.after_logout.iter().any(|a| a == address)
    }

    pub(super) fn allow(&mut self, account: Uuid) -> Result<()> {
        self.assigns()?;
        if self.0.allowed.contains(&account) {
            return Err(refusal(Kind::Precondition, "they may use it already"));
        }
        self.0.allowed.push(account);
        self.0.version += 1;
        Ok(())
    }

    pub(super) fn forbid(&mut self, account: Uuid) -> Result<()> {
        self.assigns()?;
        if !self.0.allowed.contains(&account) {
            return Err(refusal(Kind::Precondition, "they may not use it anyway"));
        }
        self.0.allowed.retain(|a| *a != account);
        self.0.version += 1;
        Ok(())
    }

    fn assigns(&self) -> Result<()> {
        if self.0.everybody {
            return Err(refusal(
                Kind::Precondition,
                "everybody may use this program",
            ));
        }
        Ok(())
    }

    /// Takes a new secret or key. The one before it stays valid, older ones go.
    pub(super) fn add_secret(&mut self, secret: Secret) -> Result<()> {
        let fits = match self.0.proof {
            Proof::Nothing => false,
            Proof::Secret => matches!(secret.known, Known::Hash(_)),
            Proof::Key => matches!(secret.known, Known::Key(_)),
        };
        if !fits {
            return Err(refusal(
                Kind::Precondition,
                "this program does not prove itself that way",
            ));
        }
        let before = self.0.secrets.pop();
        self.0.secrets = before.into_iter().chain([secret]).collect();
        self.0.version += 1;
        Ok(())
    }
}

fn invalid<T>(text: String) -> Result<T> {
    Err(refusal(Kind::Invalid, text))
}

fn clean_addresses(all: Vec<String>) -> Result<Vec<String>> {
    if all.len() > MAX_ADDRESSES {
        return invalid(format!("at most {MAX_ADDRESSES} addresses"));
    }
    all.into_iter().map(clean_address).collect()
}

fn clean_address(a: String) -> Result<String> {
    let a = a.trim().to_owned();
    if is_address(&a) {
        return Ok(a);
    }
    invalid(format!(
        "{a:?} cannot be used: write the whole address with https:// (http:// only for localhost), without # and without *"
    ))
}

/// The answer to a sign-in goes there, so it must not travel in the open.
pub(super) fn is_address(s: &str) -> bool {
    let odd = |c: char| c.is_whitespace() || c.is_control() || c == '*' || c == '\\';
    // Browsers forgive a third slash and take what follows for the host.
    let host_first = s
        .split_once("://")
        .is_some_and(|(_, rest)| !rest.starts_with('/'));
    if s.len() > MAX_ADDRESS || s.contains(odd) || !host_first {
        return false;
    }
    let Ok(url) = Url::parse(s) else {
        return false;
    };
    let here = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    (url.scheme() == "https" || (url.scheme() == "http" && here))
        && url.has_host()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn new() -> New {
        New {
            id: "wiki".into(),
            settings: Settings {
                name: " Wiki ".into(),
                icon: "book-open".into(),
                redirects: vec!["https://wiki.example.test/callback".into()],
                after_logout: vec!["https://wiki.example.test/".into()],
                backchannel_logout: Some("https://wiki.example.test/logout ".into()),
                algorithm: Algorithm::Es256,
                pkce_optional: false,
                may_type: false,
                may_move: false,
            },
            proof: Proof::Secret,
            everybody: false,
        }
    }

    pub fn person(id: u128, groups: &[(u128, &str)]) -> Person {
        let groups = groups.iter();
        Person {
            id: Uuid::from_u128(id),
            name: "Ada".into(),
            username: Some("ada".into()),
            language: None,
            email: "ada@example.test".into(),
            groups: groups
                .map(|(id, name)| (Uuid::from_u128(*id), (*name).to_owned()))
                .collect(),
        }
    }

    fn secret(id: u128) -> Secret {
        Secret {
            id: Uuid::from_u128(id),
            known: Known::Hash(vec![1]),
            created_at: Time::UNIX_EPOCH,
        }
    }

    pub fn client(new: New) -> Result<Client> {
        let secret = (new.proof != Proof::Nothing).then(|| secret(1));
        Client::new(TenantId(Uuid::nil()), new, secret, Time::UNIX_EPOCH)
    }

    #[test]
    fn what_an_admin_may_enter() {
        assert_eq!(client(new()).unwrap().data().name, "Wiki");
        type Change = fn(&mut New);
        let bad: [(&str, Change); 8] = [
            ("no name", |n| n.settings.name = " ".into()),
            ("no id", |n| n.id = String::new()),
            ("an id with capitals", |n| n.id = "Wiki".into()),
            ("an id with a space", |n| n.id = "a b".into()),
            ("no address", |n| n.settings.redirects = vec![]),
            ("a bad address to come back to", |n| {
                n.settings.after_logout = vec!["http://wiki.example.test".into()];
            }),
            ("a bad address to hear of a sign-out", |n| {
                n.settings.backchannel_logout = Some(String::new());
            }),
            ("a public one without PKCE", |n| {
                (n.proof, n.settings.pkce_optional) = (Proof::Nothing, true);
            }),
        ];
        for (what, change) in bad {
            let mut n = new();
            change(&mut n);
            assert!(client(n.clone()).is_err(), "{what}");
            // Nor does a later change let it in.
            let mut c = client(new()).unwrap();
            if n.id == "wiki" && n.proof == Proof::Secret {
                assert!(c.change(n.settings).is_err(), "{what}");
                assert_eq!(c, client(new()).unwrap());
            }
        }
    }

    #[test]
    fn addresses() {
        for good in [
            "https://wiki.example.test/callback",
            "https://wiki.example.test:8443/callback?from=idp",
            "http://localhost:5173/callback",
            "http://127.0.0.1:3000/",
            "http://[::1]:3000/",
        ] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "",
            "wiki.example.test/callback",
            "http://wiki.example.test/callback",
            "http://localhost.example.test/",
            "https://wiki.example.test/#here",
            "https://*.example.test/callback",
            "https://ada:secret@wiki.example.test/",
            "https://ada@wiki.example.test/",
            "https:///callback",
            "https://wiki.example.test/a b",
            "https://wiki.example.test\\@evil.test/",
            "javascript:alert(1)",
            "data:text/html,x",
            "app.wiki:/callback",
        ] {
            assert!(!is_address(bad), "{bad:?}");
        }
    }

    #[test]
    fn who_may_use_it() {
        let (family, work) = ((7, "family"), (8, "work"));
        let (ada, bob) = (person(1, &[family, work]), person(2, &[work]));
        let mut c = client(new()).unwrap();
        assert!(!c.may_use(&ada), "nobody, at first");
        c.allow(ada.id).unwrap();
        assert!(c.may_use(&ada) && !c.may_use(&bob));
        assert!(c.allow(ada.id).is_err() && c.forbid(bob.id).is_err());
        c.forbid(ada.id).unwrap();
        assert!(!c.may_use(&ada));
        assert_eq!(c.data().version, 3);

        c.set_access(Access {
            everybody: false,
            people: vec![],
            groups: vec![Uuid::from_u128(7)],
        });
        assert!(c.may_use(&ada) && !c.may_use(&bob));
        let known: Vec<&str> = c.groups_of(&ada).collect();
        assert_eq!(known, ["family"], "work is none of its business");

        c.0.by_role.groups = vec![Uuid::from_u128(8)];
        assert!(c.may_use(&bob), "by a role that the group has");
        assert_eq!(c.groups_of(&bob).count(), 0, "it is not told");

        let mut open = client(New {
            everybody: true,
            ..new()
        });
        let open = open.as_mut().unwrap();
        assert!(open.may_use(&bob));
        assert!(open.allow(ada.id).is_err() && open.forbid(ada.id).is_err());
    }

    #[test]
    fn two_secrets_at_most() {
        let mut c = client(new()).unwrap();
        c.add_secret(secret(2)).unwrap();
        c.add_secret(secret(3)).unwrap();
        let ids: Vec<u128> = c.data().secrets.iter().map(|s| s.id.as_u128()).collect();
        assert_eq!(ids, [2, 3]);
        let key = Secret {
            known: Known::Key("{}".into()),
            ..secret(4)
        };
        assert!(c.add_secret(key).is_err());
        let mut public = client(New {
            proof: Proof::Nothing,
            ..new()
        });
        assert!(public.as_mut().unwrap().add_secret(secret(5)).is_err());
    }

    #[test]
    fn connected_anew() {
        let mut old = new();
        old.settings.pkce_optional = true;
        let mut c = client(old).unwrap();
        c.add_secret(secret(2)).unwrap();
        c.allow(Uuid::from_u128(9)).unwrap();
        c.0.proved_at = Some(Time::UNIX_EPOCH);
        let version = c.data().version;
        let key = Secret {
            known: Known::Key("{}".into()),
            ..secret(3)
        };
        let told = Registration {
            name: "Something else".into(),
            redirects: vec![
                "https://wiki.example.test/new".into(),
                "https://wiki.example.test/callback".into(),
            ],
            ..Registration::default()
        };
        c.renew(key.clone(), told).unwrap();
        let d = c.data();
        assert_eq!((&d.secrets, d.proof), (&vec![key], Proof::Key), "no other");
        assert_eq!(d.version, version + 1);
        assert_eq!(
            (d.name.as_str(), &d.allowed[..]),
            ("Wiki", &[Uuid::from_u128(9)][..])
        );
        let both = [
            "https://wiki.example.test/callback",
            "https://wiki.example.test/new",
        ];
        assert_eq!(d.redirects, both);
        assert_eq!(
            d.backchannel_logout.as_deref(),
            Some("https://wiki.example.test/logout")
        );
        assert!(!d.pkce_optional);
        assert_eq!(
            (d.connected_at, d.proved_at),
            (Some(Time::UNIX_EPOCH), None)
        );
    }

    #[test]
    fn addresses_are_compared_letter_by_letter() {
        let c = client(new()).unwrap();
        assert!(c.redirects_to("https://wiki.example.test/callback"));
        for other in [
            "https://wiki.example.test/callback/",
            "https://wiki.example.test/Callback",
            "https://wiki.example.test/callback?x=1",
            "https://WIKI.example.test/callback",
            "https://wiki.example.test:443/callback",
            "https://wiki.example.test/a/../callback",
            "",
        ] {
            assert!(!c.redirects_to(other), "{other:?}");
        }
        assert!(c.returns_to("https://wiki.example.test/"));
        assert!(!c.returns_to("https://wiki.example.test/callback"));
    }
}
