use super::client::{Client, Proof};
use super::moving::{FRESH, Purpose};
use super::{Login, Problem, problem};
use crate::kernel::{Duration, TenantId, Time, Uuid};

/// How long a pushed request waits to be opened.
pub const PUSHED_LENGTH: Duration = Duration::seconds(90);
/// How long an opened one waits until the person is signed in.
pub const REQUEST_LENGTH: Duration = Duration::minutes(15);

const MAX_VALUE: usize = 4000;
/// Of all values together. Anybody can make idp keep a request for a while.
const MAX_REQUEST: usize = 8000;

/// What a request consists of. Nothing else is kept.
const KNOWN: &[&str] = &[
    "response_type",
    "response_mode",
    "redirect_uri",
    "scope",
    "state",
    "nonce",
    "code_challenge",
    "code_challenge_method",
    "prompt",
    "max_age",
    "acr_values",
    "login_hint",
    "idp_purpose",
    "move_email",
    "move_name",
    "move_administrative",
    "request",
];

/// The parameters of a request as they came.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Params(pub Vec<(String, String)>);

impl Params {
    /// The value of a parameter; one without a value counts as not there
    /// (RFC 6749, 3.1). Two of the same are refused, since two readers could
    /// take different ones.
    pub fn get(&self, name: &str) -> Result<Option<&str>, Problem> {
        let mut found = self.0.iter().filter(|(n, _)| n == name);
        let value = found.next().map(|(_, v)| v.as_str());
        if found.next().is_some() {
            return Err(problem(
                "invalid_request",
                "a parameter is there more than once",
            ));
        }
        if value.is_some_and(|v| v.len() > MAX_VALUE) {
            return Err(problem("invalid_request", "a parameter is too long"));
        }
        Ok(value.filter(|v| !v.is_empty()))
    }

    /// The part that belongs to a request; refuses what cannot be read.
    pub(super) fn known(&self) -> Result<Params, Problem> {
        let mut known = vec![];
        for name in KNOWN {
            let value = self.get(name)?;
            known.extend(value.map(|v| ((*name).to_owned(), v.to_owned())));
        }
        if known.iter().map(|(_, v)| v.len()).sum::<usize>() > MAX_REQUEST {
            return Err(problem("invalid_request", "the request is too long"));
        }
        Ok(Params(known))
    }

    pub(super) fn need(&self, name: &str, text: &'static str) -> Result<&str, Problem> {
        self.get(name)?.ok_or(problem("invalid_request", text))
    }
}

/// A request that waits on the server: pushed by the program, or put down
/// while the person signs in. The first browser that opens it has it for
/// itself, and it yields one code (T7, T8).
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub tenant: TenantId,
    /// The hash of the reference that is in the address.
    pub reference: Vec<u8>,
    pub client: String,
    pub params: Params,
    /// The hash of a password that comes with somebody who moves in.
    pub hash: Option<String>,
    /// The program itself sent it, not a browser.
    pub pushed: bool,
    pub expires_at: Time,
    /// Since when a browser has it, and the hash of which one.
    pub opened: Option<(Time, Vec<u8>)>,
    /// Whose yes there is to what it is for.
    pub agreed: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prompt {
    /// Sign in if necessary.
    Usual,
    /// Ask nothing; say so if it would be necessary.
    Never,
    /// Sign in, whoever is signed in.
    Always,
    /// Open an account if nobody is signed in ("Initiating User Registration
    /// via OpenID Connect 1.0").
    Create,
}

/// What a program asks for, checked.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Request {
    pub scopes: Vec<String>,
    pub nonce: Option<String>,
    /// PKCE: the hash of what the program will show when it redeems the code.
    pub challenge: Option<String>,
    pub prompt: Prompt,
    pub max_age: Option<Duration>,
    /// The weakest sign-in that the program takes, as a rank; 0 is any.
    pub strength: usize,
    pub purpose: Option<Purpose>,
}

/// The values of `acr`, the weakest first (docu/accounts.md).
pub const STRENGTHS: &[&str] = &["1", "2", "phr"];

fn rank(acr: &str) -> Option<usize> {
    STRENGTHS.iter().position(|s| *s == acr)
}

impl Request {
    /// Reads a request whose program and redirect address are right already,
    /// so that the program can be told what is wrong with the rest.
    pub fn read(client: &Client, params: &Params, pushed: bool) -> Result<Request, Problem> {
        if params.get("request")?.is_some() {
            return Err(problem("request_not_supported", "use a pushed request"));
        }
        if client.data().proof == Proof::Key && !pushed {
            return Err(problem(
                "invalid_request",
                "this program has to push its requests",
            ));
        }
        match params.need("response_type", "response_type is missing")? {
            "code" => {}
            _ => {
                return Err(problem(
                    "unsupported_response_type",
                    "only response_type=code",
                ));
            }
        }
        if !matches!(params.get("response_mode")?, None | Some("query")) {
            return Err(problem("invalid_request", "only response_mode=query"));
        }
        let scopes: Vec<String> = params
            .get("scope")?
            .unwrap_or_default()
            .split(' ')
            .filter(|s| super::SCOPES.contains(s))
            .map(str::to_owned)
            .collect();
        if !scopes.iter().any(|s| s == "openid") {
            return Err(problem("invalid_scope", "the scope openid is missing"));
        }
        let prompts: Vec<&str> = params
            .get("prompt")?
            .unwrap_or_default()
            .split(' ')
            .collect();
        let prompt = match prompts[..] {
            ["none"] => Prompt::Never,
            ["create"] => Prompt::Create,
            _ if prompts.contains(&"none") => {
                return Err(problem("invalid_request", "prompt=none stands alone"));
            }
            _ if prompts.contains(&"create") => {
                return Err(problem("invalid_request", "prompt=create stands alone"));
            }
            _ if prompts.contains(&"login") || prompts.contains(&"select_account") => {
                Prompt::Always
            }
            _ => Prompt::Usual,
        };
        let purpose = Purpose::read(client, params, pushed)?;
        let prompt = match (&purpose, prompt) {
            (None, prompt) => prompt,
            (Some(_), Prompt::Never) => {
                return Err(problem(
                    "invalid_request",
                    "nobody can agree to this unseen",
                ));
            }
            // Whoever separates an account does it now, not some open window.
            (Some(Purpose::Separate), _) => Prompt::Always,
            (Some(Purpose::Move(_)), _) => Prompt::Usual,
        };
        let max_age = params.get("max_age")?.map(|v| {
            let seconds = v.parse::<u32>();
            let seconds = seconds.map_err(|_| problem("invalid_request", "max_age is no number"));
            Ok::<_, Problem>(Duration::seconds(seconds?.into()))
        });
        Ok(Request {
            scopes,
            nonce: params.get("nonce")?.map(str::to_owned),
            challenge: challenge(client, params)?,
            prompt,
            max_age: match (max_age.transpose()?, &purpose) {
                (age, Some(Purpose::Move(_))) => Some(age.map_or(FRESH, |a| a.min(FRESH))),
                (age, _) => age,
            },
            // Any of them will do. One that nobody knows here asks for nothing:
            // the program reads in the token what it got.
            strength: params
                .get("acr_values")?
                .unwrap_or_default()
                .split(' ')
                .filter_map(rank)
                .min()
                .unwrap_or_default(),
            purpose,
        })
    }

    /// Whether somebody who is signed in has to do it again. `since` is when
    /// the request was opened: whoever signed in after that did it for it, as
    /// well as they can.
    pub fn wants_sign_in(&self, login: &Login, since: Time, now: Time) -> bool {
        let too_old = self
            .max_age
            .is_some_and(|max| now - login.signed_in_at > max);
        let too_weak = rank(&login.acr).unwrap_or_default() < self.strength;
        (self.prompt == Prompt::Always || too_old || too_weak) && login.signed_in_at < since
    }
}

fn challenge(client: &Client, params: &Params) -> Result<Option<String>, Problem> {
    let method = params.get("code_challenge_method")?;
    let Some(challenge) = params.get("code_challenge")? else {
        if client.data().pkce_optional && method.is_none() {
            return Ok(None);
        }
        return Err(problem("invalid_request", "code_challenge is missing"));
    };
    // Without a method it would be `plain`, which protects nothing.
    if method != Some("S256") {
        return Err(problem(
            "invalid_request",
            "only code_challenge_method=S256",
        ));
    }
    let letters = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if challenge.len() != 43 || !challenge.bytes().all(letters) {
        return Err(problem("invalid_request", "code_challenge is no S256 hash"));
    }
    Ok(Some(challenge.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::super::client::tests::{client, new};
    use super::super::client::{New, Settings};
    use super::*;
    use crate::kernel::Uuid;

    fn params(all: &[(&str, &str)]) -> Params {
        let own = |(n, v): &(&str, &str)| ((*n).to_owned(), (*v).to_owned());
        Params(all.iter().map(own).collect())
    }

    const HASH: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    const GOOD: &[(&str, &str)] = &[
        ("response_type", "code"),
        ("scope", "openid email unknown"),
        ("code_challenge", HASH),
        ("code_challenge_method", "S256"),
    ];

    /// The good request with some parameters changed; without a value they
    /// are left out.
    fn with(changes: &[(&str, &str)]) -> Params {
        let kept = GOOD
            .iter()
            .filter(|(n, _)| !changes.iter().any(|c| c.0 == *n));
        params(&kept.chain(changes).copied().collect::<Vec<_>>())
    }

    #[test]
    fn what_a_program_may_ask() {
        let c = client(new()).unwrap();
        let read = |changes: &[(&str, &str)]| Request::read(&c, &with(changes), false);
        let r = read(&[("nonce", "n"), ("max_age", "60")]).unwrap();
        assert_eq!(r.scopes, ["openid", "email"]);
        assert_eq!(r.nonce.as_deref(), Some("n"));
        assert_eq!(r.max_age, Some(Duration::MINUTE));
        for (prompt, expected) in [
            ("", Prompt::Usual),
            ("consent", Prompt::Usual),
            ("none", Prompt::Never),
            ("login", Prompt::Always),
            ("consent select_account", Prompt::Always),
            ("create", Prompt::Create),
        ] {
            assert_eq!(read(&[("prompt", prompt)]).unwrap().prompt, expected);
        }

        for (changes, code) in [
            (&[("response_type", "")][..], "invalid_request"),
            (&[("response_type", "token")], "unsupported_response_type"),
            (
                &[("response_type", "code id_token")],
                "unsupported_response_type",
            ),
            (&[("response_mode", "fragment")], "invalid_request"),
            (&[("scope", "email")], "invalid_scope"),
            (&[("scope", "")], "invalid_scope"),
            (&[("prompt", "none login")], "invalid_request"),
            (&[("prompt", "create login")], "invalid_request"),
            (&[("max_age", "-1")], "invalid_request"),
            (&[("max_age", "soon")], "invalid_request"),
            (&[("request", "ey…")], "request_not_supported"),
            (&[("nonce", "a"), ("nonce", "b")], "invalid_request"),
            (&[("code_challenge", "")], "invalid_request"),
            (&[("code_challenge", "short")], "invalid_request"),
            (&[("code_challenge_method", "")], "invalid_request"),
            (&[("code_challenge_method", "plain")], "invalid_request"),
        ] {
            assert_eq!(read(changes).unwrap_err().code, code, "{changes:?}");
        }
        let long = "x".repeat(MAX_VALUE + 1);
        assert!(read(&[("nonce", &long)]).is_err());
    }

    #[test]
    fn what_is_kept_of_a_request() {
        let all = params(&[("state", "s"), ("client_secret", "x"), ("other", "y")]);
        assert_eq!(all.known(), Ok(params(&[("state", "s")])));
        let long = "x".repeat(MAX_VALUE);
        let mut most = vec![("state", long.as_str()), ("nonce", &long)];
        assert!(params(&most).known().is_ok());
        most.push(("prompt", "x"));
        assert!(params(&most).known().is_err());
    }

    #[test]
    fn what_depends_on_the_program() {
        let none = &[("code_challenge", ""), ("code_challenge_method", "")];
        let old = client(New {
            settings: Settings {
                pkce_optional: true,
                may_type: false,
                may_move: false,
                ..new().settings
            },
            ..new()
        });
        let old = old.unwrap();
        assert!(Request::read(&old, &with(none), false).is_ok());
        assert!(Request::read(&old, &with(&none[..1]), false).is_err());
        let public = client(New {
            proof: Proof::Nothing,
            ..new()
        });
        assert!(Request::read(&public.unwrap(), &with(none), false).is_err());
        let own = client(New {
            proof: Proof::Key,
            ..new()
        });
        let own = own.unwrap();
        assert!(Request::read(&own, &with(&[]), false).is_err());
        assert!(Request::read(&own, &with(&[]), true).is_ok());
    }

    #[test]
    fn when_to_sign_in_again() {
        let c = client(new()).unwrap();
        let start = Time::UNIX_EPOCH;
        let at = |s: i64| start + Duration::seconds(s);
        for (changes, signed_in, opened, now, expected) in [
            (&[("prompt", "")], 0, 100, 100, false),
            (&[("prompt", "create")], 0, 100, 100, false),
            (&[("prompt", "login")], 0, 100, 100, true),
            (&[("prompt", "login")], 110, 100, 111, false),
            (&[("max_age", "60")], 0, 60, 60, false),
            (&[("max_age", "60")], 0, 61, 61, true),
            // Signing in took longer than the program allows. Once is enough.
            (&[("max_age", "0")], 110, 100, 115, false),
        ] {
            let r = Request::read(&c, &with(changes), false).unwrap();
            let again = r.wants_sign_in(&login("1", at(signed_in)), at(opened), at(now));
            assert_eq!(again, expected, "{changes:?} {signed_in} {opened} {now}");
        }
    }

    fn login(acr: &str, signed_in_at: Time) -> Login {
        Login {
            account: Uuid::nil(),
            session: Uuid::nil(),
            signed_in_at,
            acr: acr.to_owned(),
            amr: vec![],
        }
    }

    /// A program asks for more than a password.
    #[test]
    fn too_weak_a_sign_in() {
        let c = client(new()).unwrap();
        let start = Time::UNIX_EPOCH;
        for (asked, acr, expected) in [
            ("", "1", false),
            ("1", "1", false),
            ("2", "1", true),
            ("2", "2", false),
            ("2", "phr", false),
            ("phr", "2", true),
            ("phr 2", "2", false),
            ("urn:unknown", "1", false),
            ("urn:unknown phr", "1", true),
        ] {
            let r = Request::read(&c, &with(&[("acr_values", asked)]), false).unwrap();
            let opened = start + Duration::MINUTE;
            let again = |at| r.wants_sign_in(&login(acr, at), opened, opened);
            assert_eq!(again(start), expected, "{asked:?} {acr}");
            assert!(!again(opened), "they did what they can");
        }
    }
}
