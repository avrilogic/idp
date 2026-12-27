//! Reads the settings from the environment.

use idp_core::kernel::{Kind, Result, refusal};

/// Every setting; docu/configuration.md describes them.
#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub addr: String,
    /// Where programs ask for themselves, with idp's own certificate
    /// (`inside.rs`); empty: nowhere.
    pub internal_addr: String,
    /// The file with the sealing keys (`seal.rs`).
    pub sealing_key_file: String,
    /// Development only: cookies without `Secure`, addresses with http.
    pub plain_http: bool,
    /// Takes the client's address from X-Forwarded-For; only behind a proxy
    /// that sets it.
    pub trust_proxy: bool,
    /// Mail server with port; empty: no mail is sent (docu/mail.md).
    pub smtp_host: String,
    pub smtp_user: String,
    pub smtp_password: String,
    /// Allows a mail server without encryption; for development.
    pub smtp_plain: bool,
    /// The sender, e.g. "Idp <no-reply@example.org>".
    pub mail_from: String,
    /// Other services that tenants may let people sign in with: name and
    /// issuer. idp calls these addresses and no others.
    pub upstreams: Vec<(String, String)>,
    /// Where the backups go, and the public key they are encrypted to
    /// (`backup.rs`); both or none.
    pub backup: Option<(String, String)>,
    /// Address and key of the postgate that takes reports about idp
    /// (docu/reports.md); both or none.
    pub postgate: Option<(String, String)>,
    /// There is a second instance (docu/instances.md).
    pub two: Option<Two>,
}

/// What an instance has to know when there are two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Two {
    /// 1 or 2.
    pub me: u8,
    /// Address and certificate of the other one.
    pub other: String,
    pub other_cert_file: String,
    /// Key and certificate of this one.
    pub key_file: String,
    /// Where it listens for the other one and for commands.
    pub listen: String,
    /// Address and certificate of the witness, if there is one.
    pub witness: Option<(String, String)>,
}

impl Two {
    fn load(text: impl Fn(&str) -> String) -> Result<Option<Two>> {
        let bad = |text: &str| Err(refusal(Kind::Invalid, text));
        let (me, other) = (text("IDP_INSTANCE"), text("IDP_OTHER"));
        if me.is_empty() && other.is_empty() {
            return Ok(None);
        }
        let me = match me.as_str() {
            "1" => 1,
            "2" => 2,
            _ => {
                return bad(
                    "IDP_INSTANCE is 1 or 2, and IDP_OTHER is the address of the other one",
                );
            }
        };
        let two = Two {
            me,
            other,
            other_cert_file: text("IDP_OTHER_CERT_FILE"),
            key_file: text("IDP_INSTANCE_KEY_FILE"),
            listen: peer_addr(&text),
            witness: match (text("IDP_WITNESS"), text("IDP_WITNESS_CERT_FILE")) {
                (at, cert) if at.is_empty() && cert.is_empty() => None,
                (at, cert) if !at.is_empty() && !cert.is_empty() => Some((at, cert)),
                _ => return bad("IDP_WITNESS and IDP_WITNESS_CERT_FILE belong together"),
            },
        };
        if [&two.other, &two.other_cert_file, &two.key_file]
            .iter()
            .any(|s| s.is_empty())
        {
            return bad(
                "a second instance needs IDP_INSTANCE, IDP_OTHER, IDP_OTHER_CERT_FILE and IDP_INSTANCE_KEY_FILE",
            );
        }
        Ok(Some(two))
    }

    /// Reads them from the process environment, for a command that needs no more.
    pub fn from_env() -> Result<Option<Two>> {
        Two::load(from_env)
    }
}

fn from_env(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_owned()
}

fn peer_addr(text: &impl Fn(&str) -> String) -> String {
    let addr = text("IDP_PEER_ADDR");
    everywhere(if addr.is_empty() {
        ":8862".into()
    } else {
        addr
    })
}

/// The settings of `idp witness`.
pub fn witness() -> Result<crate::instance::witness::Settings> {
    let need = |name: &str| match from_env(name) {
        v if v.is_empty() => Err(refusal(Kind::Invalid, format!("{name} is missing"))),
        v => Ok(v),
    };
    Ok(crate::instance::witness::Settings {
        listen: peer_addr(&from_env),
        key_file: need("IDP_INSTANCE_KEY_FILE")?,
        instances: [need("IDP_FIRST_CERT_FILE")?, need("IDP_SECOND_CERT_FILE")?],
        file: need("IDP_WITNESS_FILE")?,
    })
}

/// The settings of `idp outpost`. None: this is another role.
pub fn outpost() -> Result<Option<crate::outpost::run::Settings>> {
    let file = from_env("IDP_OUTPOST_FILE");
    if file.is_empty() {
        return Ok(None);
    }
    let addr = from_env("IDP_OUTPOST_ADDR");
    let line = match from_env("IDP_OUTPOST_LINE_FILE") {
        path if path.is_empty() => from_env("IDP_OUTPOST_LINE"),
        path => std::fs::read_to_string(path)
            .map_err(|e| refusal(Kind::Invalid, format!("read IDP_OUTPOST_LINE_FILE: {e}")))?
            .trim()
            .to_owned(),
    };
    Ok(Some(crate::outpost::run::Settings {
        // Only for the proxy beside it.
        listen: everywhere(if addr.is_empty() {
            "127.0.0.1:8870".into()
        } else {
            addr
        }),
        line: Some(line).filter(|l| !l.is_empty()),
        file: file.into(),
    }))
}

const UPSTREAMS: &str = "Google=https://accounts.google.com";

/// Reads `Name=issuer, Name=issuer`.
fn upstreams(s: &str, plain_http: bool) -> Result<Vec<(String, String)>> {
    let all = s.split(',').map(str::trim).filter(|one| !one.is_empty());
    all.map(|one| {
        let fine = |issuer: &str| {
            issuer.starts_with("https://") || (plain_http && issuer.starts_with("http://"))
        };
        match one.split_once('=') {
            Some((name, issuer)) if !name.trim().is_empty() && fine(issuer.trim()) => Ok((
                name.trim().to_owned(),
                issuer.trim().trim_end_matches('/').to_owned(),
            )),
            _ => Err(refusal(
                Kind::Invalid,
                format!("IDP_UPSTREAMS: write {one:?} as Name=https://address"),
            )),
        }
    })
    .collect()
}

/// Where the service listens, also for `healthcheck`, which needs no more.
pub fn addr(get: impl Fn(&str) -> Option<String>) -> String {
    let addr = get("IDP_ADDR").filter(|v| !v.is_empty());
    everywhere(addr.unwrap_or_else(|| ":8860".into()))
}

/// `:8860` means every address of the machine.
fn everywhere(addr: String) -> String {
    match addr.strip_prefix(':') {
        Some(port) => format!("0.0.0.0:{port}"),
        None => addr,
    }
}

impl Config {
    /// Reads `IDP_*` variables through `get`.
    pub fn load(get: impl Fn(&str) -> Option<String>) -> Result<Config> {
        let get = |name: &str| get(name).filter(|v| !v.is_empty());
        let boolean = |name: &str, default: bool| match get(name).as_deref() {
            None => Ok(default),
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            Some(v) => Err(refusal(
                Kind::Invalid,
                format!("{name} must be true or false, not {v:?}"),
            )),
        };
        let secret = |name: &str| -> Result<String> {
            match get(&format!("{name}_FILE")) {
                Some(file) => std::fs::read_to_string(&file)
                    .map(|s| s.trim().to_owned())
                    .map_err(|e| refusal(Kind::Invalid, format!("read {name}_FILE: {e}"))),
                None => Ok(get(name).unwrap_or_default().trim().to_owned()),
            }
        };
        let text = |name: &str| get(name).unwrap_or_default().trim().to_owned();
        let (smtp_host, mail_from) = (text("IDP_SMTP_HOST"), text("IDP_MAIL_FROM"));
        if !smtp_host.is_empty() && mail_from.is_empty() {
            return Err(refusal(Kind::Invalid, "IDP_SMTP_HOST needs IDP_MAIL_FROM"));
        }
        let backup = match (text("IDP_BACKUP_DIR"), secret("IDP_BACKUP_KEY")?) {
            (dir, key) if dir.is_empty() && key.is_empty() => None,
            (dir, key) if !dir.is_empty() && !key.is_empty() => Some((dir, key)),
            _ => {
                let both = "IDP_BACKUP_DIR and IDP_BACKUP_KEY belong together";
                return Err(refusal(Kind::Invalid, both));
            }
        };
        let postgate = match (text("IDP_POSTGATE_URL"), secret("IDP_POSTGATE_KEY")?) {
            (url, key) if url.is_empty() && key.is_empty() => None,
            (url, _) if !url.is_empty() && !url.starts_with("http") => {
                let how = "IDP_POSTGATE_URL is an address with https://";
                return Err(refusal(Kind::Invalid, how));
            }
            (url, key) if !url.is_empty() && !key.is_empty() => {
                Some((url.trim_end_matches('/').to_owned(), key))
            }
            _ => {
                let both = "IDP_POSTGATE_URL and IDP_POSTGATE_KEY belong together";
                return Err(refusal(Kind::Invalid, both));
            }
        };
        let database_url = secret("IDP_DATABASE_URL")?;
        if database_url.is_empty() {
            return Err(refusal(Kind::Invalid, "IDP_DATABASE_URL is missing"));
        }
        let plain_http = boolean("IDP_PLAIN_HTTP", false)?;
        Ok(Config {
            backup,
            postgate,
            two: Two::load(text)?,
            upstreams: upstreams(
                get("IDP_UPSTREAMS").as_deref().unwrap_or(UPSTREAMS),
                plain_http,
            )?,
            smtp_user: text("IDP_SMTP_USER"),
            smtp_password: secret("IDP_SMTP_PASSWORD")?,
            smtp_plain: boolean("IDP_SMTP_PLAIN", false)?,
            smtp_host,
            mail_from,
            database_url,
            addr: addr(get),
            internal_addr: everywhere(text("IDP_INTERNAL_ADDR")),
            sealing_key_file: text("IDP_SEALING_KEY_FILE"),
            plain_http,
            trust_proxy: boolean("IDP_TRUST_PROXY", false)?,
        })
    }

    /// Reads the process environment.
    pub fn from_env() -> Result<Config> {
        Config::load(|name| std::env::var(name).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(env: &[(&str, &str)]) -> Result<Config> {
        Config::load(|name| {
            let found = env.iter().find(|(n, _)| *n == name);
            found.map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn settings() {
        assert!(load(&[]).is_err(), "the database address is required");
        let url = ("IDP_DATABASE_URL", "postgres://x");
        let c = load(&[url]).unwrap();
        assert_eq!(
            (c.addr.as_str(), c.plain_http, c.trust_proxy),
            ("0.0.0.0:8860", false, false)
        );
        let c = load(&[url, ("IDP_PLAIN_HTTP", "true")]).unwrap();
        assert!(c.plain_http);

        let wrong = load(&[url, ("IDP_PLAIN_HTTP", "maybe")]);
        assert!(wrong.is_err(), "a wrong value is refused, not ignored");
        let half = load(&[url, ("IDP_BACKUP_DIR", "/backup")]);
        assert!(half.is_err(), "a backup without a key");
        let half = load(&[url, ("IDP_POSTGATE_URL", "https://postgate.test")]);
        assert!(half.is_err(), "an inbox without its key");
        let inbox = [
            ("IDP_POSTGATE_URL", "https://postgate.test/"),
            ("IDP_POSTGATE_KEY", "pgk_1"),
        ];
        let c = load(&[url, inbox[0], inbox[1]]).unwrap();
        let there = ("https://postgate.test".to_owned(), "pgk_1".to_owned());
        assert_eq!(c.postgate, Some(there));
        let half = load(&[url, ("IDP_SMTP_HOST", "mx.example.org:587")]);
        assert!(half.is_err(), "a mail server needs a sender");

        let two = [
            url,
            ("IDP_INSTANCE", "2"),
            ("IDP_OTHER", "10.0.0.1:8862"),
            ("IDP_OTHER_CERT_FILE", "/secrets/other.pem"),
            ("IDP_INSTANCE_KEY_FILE", "/secrets/instance.pem"),
        ];
        assert_eq!(load(&[url]).unwrap().two, None);
        let found = load(&two).unwrap().two.unwrap();
        assert_eq!((found.me, found.listen.as_str()), (2, "0.0.0.0:8862"));
        for left_out in 1..two.len() {
            let mut some = two.to_vec();
            some.remove(left_out);
            assert!(load(&some).is_err(), "without {}", two[left_out].0);
        }
        let mut third = two;
        third[1].1 = "3";
        assert!(load(&third).is_err(), "there is no third instance");

        let google = (
            "Google".to_owned(),
            "https://accounts.google.com".to_owned(),
        );
        assert_eq!(load(&[url]).unwrap().upstreams, [google]);
        let two = "A=https://a.test/, B = https://b.test";
        let two = load(&[url, ("IDP_UPSTREAMS", two)]).unwrap().upstreams;
        assert_eq!(two[0].1, "https://a.test");
        assert_eq!(two[1].0, "B");
        for bad in [
            "https://a.test",
            "A=a.test",
            "A=http://a.test",
            "=https://a.test",
        ] {
            assert!(load(&[url, ("IDP_UPSTREAMS", bad)]).is_err(), "{bad}");
        }
    }
}
