//! Programs connect themselves (specs/012-pairing/contracts/http.md): the line
//! that an administrator copies, and what a program asks with it. Only at the
//! internal address, like everything that programs ask for themselves.

use std::sync::Arc;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::{Kind, Result, TenantId, refusal};
use idp_core::outpost;
use idp_core::provider::{
    Asking, Client, Failure, Knock, Problem, Registered, Registration, Service, Site, Software,
};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::db::Db;
use crate::inside::{self, Inside};
use crate::outposts;
use crate::provider::http::{Asked, Caller, answer, broken, refused};
use crate::seal::Keys;
use crate::sites::Sites;

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[CA, REGISTER];

const CA: &str = "/ca";
const REGISTER: &str = "/oauth/register";

/// Bytes of a registration at most.
const MAX: usize = 8 << 10;
/// Seconds after which one that waits asks again.
const INTERVAL: u32 = 5;

/// Writes the lines that connect a program with idp.
#[derive(Clone)]
pub struct Lines {
    pub db: Db,
    pub keys: Arc<Keys>,
    pub sites: Sites,
}

impl Lines {
    /// Whether there is an address where programs connect.
    pub async fn are_possible(&self, t: TenantId) -> Result<bool> {
        let t = self.sites.tenants.by_id(t).await?;
        Ok(self.sites.plain_http || t.internal_host.is_some())
    }

    /// The line without a key. It holds nothing secret.
    pub async fn line(&self, t: TenantId) -> Result<String> {
        let t = self.sites.tenants.by_id(t).await?;
        let issuer = self.sites.origin(&t);
        if self.sites.plain_http {
            return Ok(format!("{issuer}/#"));
        }
        let Some(at) = t.internal_host else {
            let text = "idp has no internal address, and programs connect there \
                        (docu/configuration.md)";
            return Err(refusal(Kind::Precondition, text));
        };
        let ca = CertificateDer::from_pem_slice(self.ca().await?.as_bytes())?;
        let print = URL_SAFE_NO_PAD.encode(Sha256::digest(&ca));
        Ok(format!("{issuer}/#at={at}&ca={print}"))
    }

    /// The same line for programs that ask, if they may and there is one.
    pub async fn for_asking(&self, t: TenantId) -> Result<Option<String>> {
        let ask = self.sites.tenants.by_id(t).await?.programs_may_ask;
        match ask && self.are_possible(t).await? {
            true => self.line(t).await.map(Some),
            false => Ok(None),
        }
    }

    async fn ca(&self) -> Result<String> {
        inside::ca_certificate(&self.db, &self.keys).await
    }
}

/// Puts a pairing key into a line.
pub fn with_key(line: &str, key: &str) -> String {
    let joint = if line.ends_with('#') { "" } else { "&" };
    format!("{line}{joint}key={key}")
}

#[derive(Clone)]
pub struct Handler {
    pub service: Arc<Service>,
    pub outposts: Arc<outpost::Service>,
    pub lines: Lines,
}

/// Needs a [`Site`], an [`Asked`] and a [`Caller`].
pub fn router(h: Handler) -> Router {
    Router::new()
        .route(CA, get(ca))
        .route(REGISTER, post(register))
        .with_state(h)
}

fn not_here(h: &Handler, inside: Option<&Extension<Inside>>) -> Option<Response> {
    let here = h.lines.sites.plain_http || inside.is_some();
    (!here).then(|| (StatusCode::NOT_FOUND, "not found").into_response())
}

/// Whoever asks here trusts nobody yet. They compare what they get with the
/// fingerprint in their line.
async fn ca(State(h): State<Handler>, inside: Option<Extension<Inside>>) -> Response {
    if let Some(res) = not_here(&h, inside.as_ref()) {
        return res;
    }
    let headers = [
        (header::CONTENT_TYPE, "application/x-pem-file"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    match h.lines.ca().await {
        Ok(pem) => (headers, pem).into_response(),
        Err(e) => broken(&e),
    }
}

/// What idp reads of a registration (RFC 7591). The rest is passed over, and
/// nothing is fetched because of it (T48).
#[derive(Deserialize)]
struct Told {
    client_id: Option<String>,
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default)]
    post_logout_redirect_uris: Vec<String>,
    backchannel_logout_uri: Option<String>,
    token_endpoint_auth_method: Option<String>,
    #[serde(default)]
    jwks: Jwks,
    software_id: Option<String>,
    software_version: Option<String>,
    #[serde(default)]
    idp_accounts: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Jwks {
    keys: Vec<Value>,
}

impl From<Told> for Registration {
    fn from(t: Told) -> Registration {
        Registration {
            client: t.client_id,
            name: t.client_name.unwrap_or_default(),
            redirects: t.redirect_uris,
            after_logout: t.post_logout_redirect_uris,
            backchannel_logout: t.backchannel_logout_uri,
            method: t.token_endpoint_auth_method,
            keys: t.jwks.keys.iter().map(Value::to_string).collect(),
            software: Software {
                id: t.software_id.unwrap_or_default(),
                version: t.software_version.unwrap_or_default(),
                accounts: t.idp_accounts,
            },
        }
    }
}

/// The header, if it is there once: of two nobody knows which counts.
pub fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut all = headers.get_all(name).iter();
    let first = all.next().filter(|_| all.next().is_none());
    first.and_then(|v| v.to_str().ok())
}

async fn register(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
    Extension(Caller(from)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(&h, inside.as_ref()) {
        return res;
    }
    let (head, body) = req.into_parts();
    let Ok(body) = to_bytes(body, MAX).await else {
        let body = json!({ "error": "a registration has 8 kB at most" });
        return answer(StatusCode::PAYLOAD_TOO_LARGE, &body);
    };
    let Ok(told) = serde_json::from_slice::<Told>(&body) else {
        return refused(Failure::Problem(Problem {
            code: "invalid_client_metadata",
            text: "the body is no JSON object as in RFC 7591",
        }));
    };
    // Whoever brings something here has a pairing key, if only a broken one, and
    // does not ask without.
    let pairing = head.headers.contains_key("authorization").then(|| {
        let words = one(&head.headers, "authorization").and_then(|v| v.split_once(' '));
        let key = words.filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"));
        key.map_or("", |(_, key)| key.trim())
    });
    let knock = Knock {
        at: &format!("{asked}{REGISTER}"),
        proof: one(&head.headers, "dpop").unwrap_or_default(),
        pairing,
        from: &from,
    };
    let done = if told.software_id.as_deref() == Some(outposts::SOFTWARE) {
        let of = (h.service.as_ref(), h.outposts.as_ref());
        let joined = outposts::join(of, site.tenant, &knock, &told.redirect_uris).await;
        joined.map(|answer| (StatusCode::CREATED, answer))
    } else {
        let done = h.service.register(&site, &knock, told.into()).await;
        done.map(|done| match done {
            Registered::Connected(client) => (StatusCode::CREATED, registered(&client)),
            Registered::Waits(a) => (StatusCode::ACCEPTED, waits(&site, &a)),
        })
    };
    let problem = match done {
        Ok((status, body)) => return answer(status, &body),
        Err(Failure::Problem(p)) => p,
        Err(fault) => return refused(fault),
    };
    // Also for whoever looks into the log of idp because nothing connects.
    tracing::warn!(why = problem.text, from, "a program was not connected");
    let status = match problem.code {
        "invalid_token" => StatusCode::UNAUTHORIZED,
        "other_host" | "access_denied" => StatusCode::FORBIDDEN,
        "temporarily_unavailable" => StatusCode::TOO_MANY_REQUESTS,
        _ => return refused(Failure::Problem(problem)),
    };
    let body = json!({ "error": problem.code, "error_description": problem.text });
    answer(status, &body)
}

/// For the administrators of the program: with this one of them says yes.
fn waits(site: &Site, a: &Asking) -> Value {
    let code = a.code();
    json!({
        "code": code,
        "link": format!("{}/admin/connect?code={code}", site.issuer),
        "ends_at": a.data().ends_at.unix_timestamp(),
        "interval": INTERVAL,
    })
}

/// What is registered now. There is no secret, and no token to change it with.
fn registered(client: &Client) -> Value {
    let c = client.data();
    let mut all = json!({
        "client_id": c.id,
        "client_id_issued_at": c.created_at.unix_timestamp(),
        "client_name": c.name,
        "redirect_uris": c.redirects,
        "post_logout_redirect_uris": c.after_logout,
        "token_endpoint_auth_method": "private_key_jwt",
    });
    if let Some(address) = &c.backchannel_logout {
        all["backchannel_logout_uri"] = json!(address);
    }
    all
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use idp_core::kernel::{Algorithm, Duration, Origin, Time, Uuid};
    use idp_core::keys::{Maker, Pair};
    use idp_core::provider::{NewPairing, PairingState};
    use tower::ServiceExt;

    use super::*;
    use crate::Parts;
    use crate::config::Config;
    use crate::db::testdb;
    use crate::sign::{Generator, proof};

    const AT: &str = "https://id.internal:8861/oauth/register";

    struct World {
        parts: Parts,
        app: Router,
        t: TenantId,
    }

    impl World {
        async fn new(db: Db) -> World {
            let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "unused".into()));
            let cfg = cfg.unwrap();
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            db.check_key(&keys).await.unwrap();
            let parts = Parts::new(&cfg, db, keys).await.unwrap();
            let me = Origin::command();
            let tenants = &parts.sites.tenants;
            let made = tenants.create(&me, "id.test", Some("id.internal:8861"), "T");
            let t = made.await.unwrap().id;
            let app = parts.router(&cfg, None);
            World { parts, app, t }
        }

        async fn ask(&self, inside: bool, req: Request) -> (u16, String) {
            let mut req = req;
            let host = match inside {
                true => "id.internal:8861",
                false => "id.test",
            };
            req.headers_mut()
                .insert(header::HOST, host.parse().unwrap());
            if inside {
                req.extensions_mut().insert(Inside);
            }
            let res = self.app.clone().oneshot(req).await.unwrap();
            let status = res.status().as_u16();
            let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
            (status, String::from_utf8(body.to_vec()).unwrap())
        }

        async fn get(&self, inside: bool, path: &str) -> (u16, String) {
            let req = Request::get(path).body(Body::empty()).unwrap();
            self.ask(inside, req).await
        }

        /// Returns the status, and the id of the program, what is wrong or the code.
        async fn send(&self, proof: &str, key: Option<&str>, body: &Value) -> (u16, String) {
            let mut req = Request::post(REGISTER).header("dpop", proof);
            if let Some(key) = key {
                req = req.header("authorization", format!("Bearer {key}"));
            }
            let req = req.body(Body::from(body.to_string())).unwrap();
            let (status, body) = self.ask(true, req).await;
            let body: Value = serde_json::from_str(&body).unwrap();
            let words = ["client_id", "error", "code"].map(|k| body.get(k));
            let word = words.into_iter().flatten().next().unwrap();
            (status, word.as_str().unwrap().to_owned())
        }

        async fn key(&self, host: &str, renews: Option<&str>) -> (Uuid, String) {
            let new = NewPairing {
                name: String::new(),
                host: host.into(),
                renews: renews.map(str::to_owned),
                length: Duration::HOUR,
            };
            let (programs, me) = (&self.parts.provider, Origin::command());
            let (pairing, key) = programs.new_pairing(self.t, &me, new).await.unwrap();
            (pairing.data().id, key)
        }

        /// How many proofs are kept, so that none is good twice.
        async fn proofs(&self) -> i64 {
            let mut tx = self.parts.db.tenant(self.t).await.unwrap();
            let sql = "SELECT count(*) FROM seen_assertions";
            sqlx::query_scalar(sql).fetch_one(tx.on()).await.unwrap()
        }

        async fn log(&self) -> Vec<String> {
            let mut tx = self.parts.db.tenant(self.t).await.unwrap();
            let sql = "SELECT action || ' ' || object FROM audit \
                       WHERE object LIKE 'client:%' OR object LIKE 'pairing:%' \
                             OR object LIKE 'asking:%' ORDER BY number";
            let log: Vec<String> = sqlx::query_scalar(sql).fetch_all(tx.on()).await.unwrap();
            // Ids of programs are readable, the others are not.
            let short = |e: String| match e.split_once(" client:") {
                Some(_) => e,
                None => e.split(' ').next().unwrap().to_owned(),
            };
            log.into_iter().map(short).collect()
        }
    }

    fn claims(at: &str, made_at: Time) -> Value {
        let jti = Uuid::now_v7().to_string();
        json!({ "htm": "POST", "htu": at, "iat": made_at.unix_timestamp(), "jti": jti })
    }

    fn fresh(pair: &Pair) -> String {
        let claims = claims(AT, crate::now());
        proof("dpop+jwt", &pair.public, pair, &claims)
    }

    fn registration(keys: &[&Pair]) -> Value {
        let keys = keys
            .iter()
            .map(|p| serde_json::from_str(&p.public).unwrap());
        json!({
            "client_name": "Field Notes",
            "redirect_uris": ["https://notes.test/back"],
            "post_logout_redirect_uris": ["https://notes.test/"],
            "token_endpoint_auth_method": "private_key_jwt",
            "software_id": "field_notes",
            "software_version": "1.4.0",
            "jwks": { "keys": keys.collect::<Vec<Value>>() },
            "idp_accounts": ["link"],
            // Passed over, and above all not called (T48).
            "jwks_uri": "https://idp.internal/keys",
            "logo_uri": "http://10.0.0.1/",
        })
    }

    /// What an administrator copies, and how a program finds out with it that
    /// this is the right idp.
    #[tokio::test]
    async fn the_line_and_what_is_behind_it() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let line = w.parts.lines.line(w.t).await.unwrap();
            let print = line.strip_prefix("https://id.test/#at=id.internal:8861&ca=");
            let (status, pem) = w.get(true, CA).await;
            assert_eq!(status, 200);
            let der = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
            let own = URL_SAFE_NO_PAD.encode(Sha256::digest(&der));
            assert_eq!((print, own.len()), (Some(own.as_str()), 43));
            assert_eq!(with_key(&line, "idpp_x"), format!("{line}&key=idpp_x"));
            assert_eq!(with_key("http://a/#", "idpp_x"), "http://a/#key=idpp_x");

            assert_eq!(w.get(false, CA).await.0, 404);
            let post = Request::post(REGISTER).body(Body::empty()).unwrap();
            assert_eq!(w.ask(false, post).await.0, 404);

            // Inside, everything but what the browser opens is inside, too.
            let discovery = "/.well-known/openid-configuration";
            for (inside, token) in [
                (true, "https://id.internal:8861/oauth/token"),
                (false, "https://id.test/oauth/token"),
            ] {
                let (_, all) = w.get(inside, discovery).await;
                let all: Value = serde_json::from_str(&all).unwrap();
                assert_eq!(all["issuer"], "https://id.test");
                assert_eq!(all["token_endpoint"], token);
                let browser = "https://id.test/oauth/authorize";
                assert_eq!(all["authorization_endpoint"], browser);
            }
        })
        .await;
    }

    #[tokio::test]
    async fn a_program_connects_itself() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let make = async || Generator.make(Algorithm::Es256).await.unwrap();
            let (own, other) = (make().await, make().await);
            let good = registration(&[&own]);
            let (id, key) = w.key("notes.test", None).await;
            assert!(key.starts_with("idpp_") && key.len() == 48);

            // Nothing of this uses the key up.
            let now = crate::now();
            let signed = |claims: &Value| proof("dpop+jwt", &own.public, &own, claims);
            let public = signed(&claims("https://id.test/oauth/register", now));
            let old = signed(&claims(AT, now - Duration::seconds(62)));
            let early = signed(&claims(AT, now + Duration::seconds(62)));
            let foreign = proof("dpop+jwt", &own.public, &other, &claims(AT, now));
            let no_proof = (400, "invalid_dpop_proof".to_owned());
            for bad in ["", &public, &old, &early, &foreign] {
                assert_eq!(w.send(bad, Some(&key), &good).await, no_proof);
            }
            let no_data = (400, "invalid_client_metadata".to_owned());
            for keys in [&[][..], &[&other], &[&own, &other]] {
                let bad = registration(keys);
                assert_eq!(w.send(&fresh(&own), Some(&key), &bad).await, no_data);
            }
            assert_eq!(w.send(&fresh(&own), Some(&key), &json!([])).await, no_data);
            let no_key = (401, "invalid_token".to_owned());
            let before = w.proofs().await;
            for bad in ["idpp_wrong", ""] {
                assert_eq!(w.send(&fresh(&own), Some(bad), &good).await, no_key);
            }
            assert_eq!(w.proofs().await, before, "strangers leave nothing");
            let mut asks = good.clone();
            asks["client_id"] = json!("field-notes");
            assert_eq!(w.send(&fresh(&own), Some(&key), &asks).await, no_key);
            let mut elsewhere = good.clone();
            elsewhere["redirect_uris"] = json!(["https://evil.test/back"]);
            elsewhere["post_logout_redirect_uris"] = json!([]);
            for _ in 0..2 {
                let refused = w.send(&fresh(&own), Some(&key), &elsewhere).await;
                assert_eq!(refused, (403, "other_host".to_owned()));
            }
            let mut large = good.clone();
            large["contacts"] = json!("x".repeat(MAX));
            assert_eq!(w.send(&fresh(&own), Some(&key), &large).await.0, 413);
            assert!(w.parts.provider.programs(w.t).await.unwrap().is_empty());

            let done = (201, "field-notes".to_owned());
            let first = fresh(&own);
            assert_eq!(w.send(&first, Some(&key), &good).await, done);
            assert_eq!(w.send(&first, Some(&key), &good).await, no_proof, "twice");
            let pairing = w.parts.provider.pairing(w.t, id).await.unwrap();
            let PairingState::Used(_, by) = &pairing.data().state else {
                panic!("{pairing:?}")
            };
            assert_eq!(by, "field-notes");
            let c = w.parts.provider.program(w.t, "field-notes").await.unwrap();
            let c = c.data();
            assert!(
                !c.everybody && c.allowed.is_empty(),
                "nobody may use it yet"
            );
            assert_eq!((c.name.as_str(), c.pkce_optional), ("Field Notes", false));
            assert_eq!(
                (c.software.id.as_str(), &c.software.accounts[..]),
                ("field_notes", &["link".to_owned()][..])
            );

            // The answer was lost: the same again, with and without the key.
            assert_eq!(w.send(&fresh(&own), Some(&key), &good).await, done);
            assert_eq!(w.send(&fresh(&own), None, &asks).await, done);
            // Somebody else with the key comes too late.
            let late = registration(&[&other]);
            for _ in 0..2 {
                assert_eq!(w.send(&fresh(&other), Some(&key), &late).await, no_key);
            }

            // Another one of the same name.
            let (_, key) = w.key("", None).await;
            let second = w.send(&fresh(&other), Some(&key), &late).await;
            assert_eq!(second, (201, "field-notes-2".to_owned()));

            // Connected anew: the key from before does not count any more.
            let new = make().await;
            let (_, key) = w.key("", Some("field-notes")).await;
            let renewed = registration(&[&new]);
            assert_eq!(w.send(&fresh(&new), Some(&key), &renewed).await, done);
            assert_eq!(w.send(&fresh(&own), None, &asks).await, no_key);
            assert_eq!(w.parts.provider.programs(w.t).await.unwrap().len(), 2);

            assert_eq!(
                w.log().await,
                [
                    "pairing.make",
                    "pairing.refused",
                    "client.connect client:field-notes",
                    "pairing.make",
                    "client.connect client:field-notes-2",
                    "pairing.make",
                    "client.renew client:field-notes",
                ]
            );
        })
        .await;
    }

    /// Without a pairing key a person who has the code decides (US5), and what
    /// they have read is what they connect (T47).
    #[tokio::test]
    async fn a_program_asks_to_be_connected() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let make = async || Generator.make(Algorithm::Es256).await.unwrap();
            let (programs, me) = (&w.parts.provider, Origin::command());
            let look = async |code: &str| programs.look_at_code(w.t, code).await;
            let kind = |e: idp_core::kernel::Error| e.kind();
            let own = make().await;
            let good = registration(&[&own]);

            let (status, code) = w.send(&fresh(&own), None, &good).await;
            assert_eq!((status, code.len()), (202, 9), "{code}");
            assert_eq!(w.send(&fresh(&own), None, &good).await, (202, code.clone()));
            let (seen, there) = look(&code.to_lowercase()).await.unwrap();
            assert_eq!((seen.name(), there.len()), ("Field Notes", 0));
            assert_eq!(seen.data().host, "notes.test");
            let link = waits(
                &Site {
                    tenant: w.t,
                    issuer: "https://id.test".into(),
                    may_ask: true,
                },
                &seen,
            );
            let page = format!("https://id.test/admin/connect?code={code}");
            assert_eq!(
                (&link["link"], &link["interval"]),
                (&json!(page), &json!(5))
            );

            // It says something else: whoever has the old code gets nothing with it.
            let mut other = good.clone();
            other["client_name"] = json!("Payroll");
            let (status, now) = w.send(&fresh(&own), None, &other).await;
            assert_eq!(status, 202);
            assert_eq!(
                look(&code).await.map(drop).map_err(kind),
                Err(Some(Kind::NotFound))
            );
            let old = programs.approve(w.t, &me, &code, "", None).await;
            assert_eq!(old.map(drop).map_err(kind), Err(Some(Kind::NotFound)));

            let yes = programs.approve(w.t, &me, &now, " Notes ", None).await;
            let c = yes.unwrap();
            let c = c.data();
            assert_eq!((c.id.as_str(), c.name.as_str()), ("notes", "Notes"));
            assert!(!c.everybody && c.allowed.is_empty(), "nobody may use it");
            assert!(look(&now).await.is_err());
            let done = (201, "notes".to_owned());
            assert_eq!(w.send(&fresh(&own), None, &other).await, done);

            // Another one at the same address is no second program there.
            let new = make().await;
            let (_, code) = w.send(&fresh(&new), None, &registration(&[&new])).await;
            let (_, there) = look(&code).await.unwrap();
            assert_eq!(there[0].data().id, "notes");
            for renews in [None, Some("elsewhere")] {
                let e = programs.approve(w.t, &me, &code, "", renews).await;
                assert_eq!(e.map(drop).map_err(kind), Err(Some(Kind::Precondition)));
            }
            let anew = programs.approve(w.t, &me, &code, "", Some("notes")).await;
            assert_eq!(anew.unwrap().data().name, "Notes");
            assert_eq!(
                w.send(&fresh(&new), None, &registration(&[&new])).await,
                done
            );
            let mut asks = good.clone();
            asks["client_id"] = json!("notes");
            let no_key = (401, "invalid_token".to_owned());
            assert_eq!(w.send(&fresh(&own), None, &asks).await, no_key);

            assert_eq!(
                w.log().await,
                [
                    "asking.begin",
                    "client.approve client:notes",
                    "asking.begin",
                    "client.approve_anew client:notes",
                ]
            );
        })
        .await;
    }

    /// Whoever hears no hears it again, and nobody fills the list (T28, T49).
    #[tokio::test]
    async fn asking_has_limits() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (programs, me) = (&w.parts.provider, Origin::command());
            let mut all = vec![];
            for _ in 0..8 {
                all.push(Generator.make(Algorithm::Es256).await.unwrap());
            }
            let ask = async |own: &Pair| w.send(&fresh(own), None, &registration(&[own])).await;

            let answers = futures_util::future::join_all(all.iter().map(&ask)).await;
            let waits = |answers: &[(u16, String)]| answers.iter().filter(|a| a.0 == 202).count();
            assert_eq!(waits(&answers), 3, "at once, from one address: {answers:?}");
            let full = (429, "temporarily_unavailable".to_owned());
            let late = answers.iter().position(|a| a.0 != 202).unwrap();
            let before = w.proofs().await;
            assert_eq!(ask(&all[late]).await, full);
            assert_eq!(w.proofs().await, before, "strangers leave nothing");

            let first = answers.iter().position(|a| a.0 == 202).unwrap();
            let (asking, _) = programs.look_at_code(w.t, &answers[first].1).await.unwrap();
            programs.refuse(w.t, &me, asking.data().id).await.unwrap();
            let no = (403, "access_denied".to_owned());
            for _ in 0..2 {
                assert_eq!(ask(&all[first]).await, no);
            }
            let code = &answers[first].1;
            assert!(programs.look_at_code(w.t, code).await.is_err());
            assert!(programs.refuse(w.t, &me, asking.data().id).await.is_err());
            assert_eq!(programs.waiting_programs(w.t).await.unwrap().len(), 2);
            assert_eq!(ask(&all[late]).await, full, "a no does not make room");

            // A day later.
            let mut tx = w.parts.db.tenant(w.t).await.unwrap();
            let sql = "UPDATE askings SET ends_at = now()";
            sqlx::query(sql).execute(tx.on()).await.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(ask(&all[late]).await.0, 202);
            assert_eq!(programs.waiting_programs(w.t).await.unwrap().len(), 1);

            // Switched off: not even whoever waited gets an answer.
            let settings = &w.parts.sites.tenants;
            let changed = settings.change(w.t, &me, "T", false, false, 3).await;
            changed.unwrap();
            assert!(w.parts.lines.for_asking(w.t).await.unwrap().is_none());
            let before = w.proofs().await;
            let no_key = (401, "invalid_token".to_owned());
            assert_eq!(ask(&all[late]).await, no_key);
            assert_eq!(w.proofs().await, before);
        })
        .await;
    }
}
