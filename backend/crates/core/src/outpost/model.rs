use url::Url;

use super::Free;
use crate::kernel::{Duration, Kind, Result, TenantId, Time, Uuid, refusal};

/// How long the line works that joins an outpost. Whoever uses it sits at the
/// machine.
pub const LINE_LENGTH: Duration = Duration::minutes(15);

const MAX_NAME: usize = 80;
/// The name of a program is made of it, and that has no more.
const MAX_HOST: usize = 64;
const MAX_HOSTS: usize = 100;
const MAX_FREE: usize = 50;
const MAX_HEADER: usize = 60;

/// Names that an app may take for who somebody is, one more for each beside
/// `X-Idp-…`. Empty: none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    pub user: String,
    pub name: String,
    pub email: String,
    pub groups: String,
}

/// What an administrator says about a host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// Paths without a sign-in, one rule each.
    pub free: Vec<String>,
    pub headers: Headers,
    /// Closes after a quarter of an hour without idp, not after a day (T21).
    pub sensitive: bool,
}

/// A host that an outpost guards.
#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    /// The program that it is at idp.
    pub program: String,
    /// What that is called. A store only reads it.
    pub name: String,
    /// As browsers write it, with a port only if it is an unusual one.
    pub host: String,
    pub free: Vec<Free>,
    pub headers: Headers,
    pub sensitive: bool,
}

impl Host {
    /// The address before its paths.
    pub fn origin(&self) -> String {
        origin(&self.host)
    }
}

/// With https; without it only on this machine.
pub fn origin(host: &str) -> String {
    let begins = |name: &str| {
        let rest = host.strip_prefix(name);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    };
    let here = ["localhost", "127.0.0.1", "[::1]"].into_iter().any(begins);
    format!("{}://{host}", if here { "http" } else { "https" })
}

/// The open half of a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub hash: Vec<u8>,
    pub ends_at: Time,
}

/// How an outpost proves itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    /// The public half of the key that it made.
    pub key: String,
    pub at: Time,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub tenant: TenantId,
    pub id: Uuid,
    /// Counts the changes. A store saves only what follows on what it has.
    pub version: i64,
    pub name: String,
    pub made_at: Time,
    pub line: Option<Line>,
    pub joined: Option<Joined>,
    /// When it asked last, and what it runs. A store writes them.
    pub asked_at: Option<Time>,
    pub software: String,
    pub hosts: Vec<Host>,
}

impl Data {
    /// Whether a host has nothing in common with those that this outpost guards.
    pub(super) fn is_apart(&self, host: &str) -> Result<()> {
        let there = |h: &&Host| name_of(&h.host) == name_of(host);
        let Some(there) = self.hosts.iter().find(there) else {
            return Ok(());
        };
        let mut text = format!("{} guards {} already", self.name, there.host);
        if there.host != host {
            text += ", and browsers keep one set of cookies for all ports of a name: \
                     give this app a name of its own";
        }
        Err(refusal(Kind::Exists, text))
    }
}

/// A host without its port.
fn name_of(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

/// One outpost and the hosts it guards. It changes through its methods only.
#[derive(Clone, Debug, PartialEq)]
pub struct Outpost(Data);

fn invalid<T>(text: &str) -> Result<T> {
    Err(refusal(Kind::Invalid, text))
}

impl Outpost {
    pub(super) fn new(
        (tenant, id): (TenantId, Uuid),
        name: &str,
        line: Vec<u8>,
        now: Time,
    ) -> Result<Outpost> {
        let name = name.trim().to_owned();
        if !(1..=MAX_NAME).contains(&name.chars().count()) || name.contains(char::is_control) {
            return invalid("the name must have 1 to 80 characters");
        }
        let mut new = Outpost(Data {
            tenant,
            id,
            version: 0,
            name,
            made_at: now,
            line: None,
            joined: None,
            asked_at: None,
            software: String::new(),
            hosts: vec![],
        });
        new.open(line, now);
        Ok(new)
    }

    /// For stores.
    pub fn restore(data: Data) -> Outpost {
        Outpost(data)
    }

    pub fn data(&self) -> &Data {
        &self.0
    }

    /// Takes a new line; the one before does not count any more. The key does,
    /// until somebody comes with this line.
    pub(super) fn open(&mut self, hash: Vec<u8>, now: Time) {
        let ends_at = now + LINE_LENGTH;
        self.0.line = Some(Line { hash, ends_at });
        self.0.version += 1;
    }

    pub fn is_open(&self, now: Time) -> bool {
        self.0.line.as_ref().is_some_and(|l| now < l.ends_at)
    }

    /// The key counts from now on, for all of its hosts, and no other. The line
    /// is used up. False: it is too late.
    #[must_use]
    pub(super) fn join(&mut self, key: String, now: Time) -> bool {
        if !self.is_open(now) {
            return false;
        }
        self.0.line = None;
        self.0.joined = Some(Joined { key, at: now });
        self.0.version += 1;
        true
    }

    /// The key that a new host gets.
    pub(super) fn key(&self) -> Result<&str> {
        match &self.0.joined {
            Some(joined) => Ok(&joined.key),
            None => {
                let text = "this outpost has not joined yet; start it with its line first";
                Err(refusal(Kind::Precondition, text))
            }
        }
    }

    pub fn host(&self, program: &str) -> Result<&Host> {
        let found = self.0.hosts.iter().find(|h| h.program == program);
        found.ok_or_else(|| refusal(Kind::NotFound, "this outpost does not guard this host"))
    }

    pub(super) fn guard(&mut self, host: Host) -> Result<()> {
        if self.0.hosts.len() >= MAX_HOSTS {
            let text = "an outpost guards 100 hosts at most";
            return Err(refusal(Kind::Exhausted, text));
        }
        self.0.is_apart(&host.host)?;
        self.0.hosts.push(host);
        self.0.version += 1;
        Ok(())
    }

    pub(super) fn change(&mut self, program: &str, new: Settings) -> Result<()> {
        let (free, headers) = new.checked()?;
        self.host(program)?;
        let host = self.0.hosts.iter_mut().find(|h| h.program == program);
        if let Some(host) = host {
            (host.free, host.headers, host.sensitive) = (free, headers, new.sensitive);
            self.0.version += 1;
        }
        Ok(())
    }
}

impl Settings {
    pub(super) fn checked(&self) -> Result<(Vec<Free>, Headers)> {
        let mut free = vec![];
        for text in self.free.iter().filter(|t| !t.trim().is_empty()) {
            let Some(rule) = Free::new(text) else {
                let text: String = text.trim().chars().take(100).collect();
                return Err(refusal(
                    Kind::Invalid,
                    format!(
                        "{text:?} cannot be free: write a path like /health, or /api/* for everything below, \
                         without .., ;, ? or %"
                    ),
                ));
            };
            if !free.contains(&rule) {
                free.push(rule);
            }
        }
        if free.len() > MAX_FREE {
            return invalid("50 free paths at most");
        }
        let h = &self.headers;
        let all = [&h.user, &h.name, &h.email, &h.groups].map(|n| n.trim().to_owned());
        for (i, name) in all.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
            if !is_header(name) {
                return invalid(
                    "a header name has letters, digits and -, and is none that proxies use themselves",
                );
            }
            if all[..i].iter().any(|n| n.eq_ignore_ascii_case(name)) {
                return invalid("each header name can stand for one thing only");
            }
        }
        let [user, name, email, groups] = all;
        let headers = Headers {
            user,
            name,
            email,
            groups,
        };
        Ok((free, headers))
    }
}

/// Whether an app can be told something in this header, without anybody else
/// taking it for something of theirs.
fn is_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // No _: many servers cannot tell it from -.
    let letters = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let edge = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let bytes = name.as_bytes();
    let own = ["x-idp-", "x-original-", "sec-", "proxy-", "access-control-"];
    let taken = [
        "accept",
        "age",
        "authorization",
        "connection",
        "content-length",
        "content-type",
        "cookie",
        "date",
        "expect",
        "forwarded",
        "host",
        "keep-alive",
        "location",
        "origin",
        "range",
        "referer",
        "set-cookie",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "user-agent",
        "via",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-forwarded-method",
        "x-forwarded-port",
        "x-forwarded-prefix",
        "x-forwarded-proto",
        "x-forwarded-server",
        "x-forwarded-uri",
        "x-real-ip",
    ];
    (1..=MAX_HEADER).contains(&name.len())
        && bytes.iter().copied().all(letters)
        && edge(bytes.first())
        && edge(bytes.last())
        && !own.iter().any(|p| name.starts_with(p))
        && !taken.contains(&name.as_str())
}

/// The host of an address that somebody typed, as browsers write it.
pub(super) fn host_of(text: &str) -> Result<String> {
    let text = text.trim();
    let whole = match text.contains("://") {
        true => text.to_owned(),
        false => format!("https://{text}"),
    };
    let bad = || {
        let text = "write the host of the app, like wiki.example.org";
        refusal(Kind::Invalid, text)
    };
    let odd = |c: char| c.is_whitespace() || c.is_control() || c == '*' || c == '\\';
    let url = Url::parse(&whole).map_err(|_| bad())?;
    let login = !url.username().is_empty() || url.password().is_some();
    let more = url.path() != "/" || url.query().is_some() || url.fragment().is_some();
    let Some(host) = url.host_str().filter(|_| !text.contains(odd)) else {
        return Err(bad());
    };
    let all = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    // Whoever writes http means it, and then it has to be this machine.
    let scheme = !text.contains("://") || origin(&all).starts_with(&format!("{}:", url.scheme()));
    if login || more || !scheme {
        return Err(bad());
    }
    if all.len() > MAX_HOST {
        return invalid("a host has 64 characters at most here");
    }
    Ok(all)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn at(minutes: i64) -> Time {
        Time::UNIX_EPOCH + Duration::minutes(minutes)
    }

    pub fn outpost() -> Outpost {
        let id = (TenantId(Uuid::nil()), Uuid::nil());
        Outpost::new(id, " home ", vec![1], at(0)).unwrap()
    }

    pub fn host(name: &str) -> Host {
        Host {
            program: name.into(),
            name: "Wiki".into(),
            host: name.into(),
            free: vec![],
            headers: Headers::default(),
            sensitive: false,
        }
    }

    #[test]
    fn a_line_works_once_and_for_a_quarter_of_an_hour() {
        let mut o = outpost();
        assert_eq!((o.data().name.as_str(), o.data().version), ("home", 1));
        assert!(o.is_open(at(14)) && !o.is_open(at(15)));
        assert!(o.key().is_err(), "no host before it has joined");
        assert!(!o.clone().join("late".into(), at(15)));

        assert!(o.join("first".into(), at(1)));
        assert_eq!(o.key().unwrap(), "first");
        assert!(!o.join("second".into(), at(2)), "used");

        o.open(vec![2], at(60));
        assert_eq!(o.key().unwrap(), "first", "until somebody comes");
        assert!(o.join("second".into(), at(61)));
        assert_eq!(o.key().unwrap(), "second");
        assert_eq!(o.data().version, 4);

        let id = (TenantId(Uuid::nil()), Uuid::nil());
        for bad in ["", "  ", "a\nb", &"x".repeat(81)] {
            assert!(Outpost::new(id, bad, vec![], at(0)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn hosts() {
        let mut o = outpost();
        o.guard(host("wiki.example.test")).unwrap();
        assert!(o.guard(host("wiki.example.test")).is_err(), "twice");
        let new = Settings {
            free: vec!["/health".into(), " ".into(), "/health".into()],
            sensitive: true,
            ..Settings::default()
        };
        assert!(o.change("other", new.clone()).is_err());
        o.change("wiki.example.test", new).unwrap();
        let h = o.host("wiki.example.test").unwrap();
        assert!(h.sensitive && h.free.len() == 1);

        for n in 1..MAX_HOSTS {
            o.guard(host(&format!("h{n}.example.test"))).unwrap();
        }
        assert!(o.guard(host("one.too.many")).is_err());
    }

    /// Browsers send a cookie to every port of a name: the session of one app would
    /// be one for the other, too (T20).
    #[test]
    fn each_host_has_a_name_of_its_own() {
        for (there, new, why) in [
            ("a.test", "a.test", "guards a.test already"),
            ("a.test", "a.test:8443", "a name of its own"),
            ("a.test:8443", "a.test:8444", "a name of its own"),
            ("[::1]:8080", "[::1]", "a name of its own"),
        ] {
            let mut o = outpost();
            o.guard(host(there)).unwrap();
            let said = o.guard(host(new)).unwrap_err().to_string();
            assert!(said.contains(why), "{there}, {new}: {said}");
            for other in ["b.test", "sub.a.test:8443", "[::2]:8080"] {
                o.guard(host(other)).unwrap();
            }
        }
    }

    #[test]
    fn how_a_host_is_written() {
        for (typed, host, origin_is) in [
            (
                "wiki.example.test",
                "wiki.example.test",
                "https://wiki.example.test",
            ),
            (
                " https://Wiki.example.test/ ",
                "wiki.example.test",
                "https://wiki.example.test",
            ),
            (
                "wiki.example.test:8443",
                "wiki.example.test:8443",
                "https://wiki.example.test:8443",
            ),
            (
                "https://wiki.example.test:443",
                "wiki.example.test",
                "https://wiki.example.test",
            ),
            (
                "bücher.example.test",
                "xn--bcher-kva.example.test",
                "https://xn--bcher-kva.example.test",
            ),
            ("localhost:5173", "localhost:5173", "http://localhost:5173"),
            (
                "http://127.0.0.1:8080",
                "127.0.0.1:8080",
                "http://127.0.0.1:8080",
            ),
            ("[::1]:8080", "[::1]:8080", "http://[::1]:8080"),
        ] {
            let read = host_of(typed);
            assert_eq!(read.as_deref().ok(), Some(host), "{typed}");
            assert_eq!(origin(host), origin_is);
        }
        for bad in [
            "",
            "http://wiki.example.test",
            "https://wiki.example.test/app",
            "https://wiki.example.test/?x",
            "ftp://wiki.example.test",
            "ada@wiki.example.test",
            "*.example.test",
            "a b",
            "javascript:alert(1)",
        ] {
            assert!(host_of(bad).is_err(), "{bad:?}");
        }
        assert!(host_of(&format!("{}.test", "x".repeat(62))).is_err());
        assert!(origin("localhost.example.test").starts_with("https://"));
    }

    #[test]
    fn header_names() {
        let names = |user: &str, email: &str| {
            let headers = Headers {
                user: user.into(),
                email: email.into(),
                ..Headers::default()
            };
            Settings {
                headers,
                ..Settings::default()
            }
            .checked()
        };
        let good = names(" Remote-User ", "X-Forwarded-Email").unwrap().1;
        assert_eq!(good.user, "Remote-User");
        assert!(names("X-authentik-username", "").is_ok());
        for bad in [
            "X-Idp-User",
            "x-idp-other",
            "Remote_User",
            "Remote User",
            "Remote-User:",
            "-User",
            "User-",
            "Host",
            "cookie",
            "Authorization",
            "X-Forwarded-For",
            "Content-Length",
            "Übung",
            "a\r\nb",
        ] {
            assert!(names(bad, "").is_err(), "{bad:?}");
        }
        assert!(
            names("Remote-User", "remote-user").is_err(),
            "one thing only"
        );
    }

    #[test]
    fn a_path_that_cannot_be_free_is_named() {
        let bad = Settings {
            free: vec!["/ok".into(), "/a/../b".into()],
            ..Settings::default()
        };
        assert!(bad.checked().unwrap_err().to_string().contains("/a/../b"));
        let many = Settings {
            free: (0..51).map(|n| format!("/{n}")).collect(),
            ..Settings::default()
        };
        assert!(many.checked().is_err());
    }
}
