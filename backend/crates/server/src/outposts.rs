//! What outposts ask idp (specs/005-outposts/contracts/http.md): to join, and
//! which hosts they guard and who may use them. They prove themselves with a key
//! of their own. Whoever asks again waits until something is new, so that a host
//! or a person that is taken away is gone within a second or two.

use std::sync::Arc;
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Router};
use idp_core::kernel::{Algorithm, Kind, Origin, Result, TenantId, async_trait, refusal};
use idp_core::outpost::{self, At, NewProgram, Picture, Service, Told};
use idp_core::provider::{self, Failure, Knock, New, Problem, Proof, Settings, Site};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::bell::{Bell, Place, Waiting};
use crate::inside::Inside;
use crate::pairing::one;
use crate::provider::http::{Asked, Caller, answer, refused};
use crate::rights::not_here;

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[HOSTS];

const HOSTS: &str = "/outpost/hosts";

/// What an outpost calls itself when it joins.
pub const SOFTWARE: &str = "idp-outpost";

/// Bytes of a question at most.
const MAX: usize = 4 << 10;
/// So long an outpost may wait for something new.
const MAX_WAIT: u64 = 25;

/// Makes a program of each host.
pub struct Programs(pub Arc<provider::Service>);

#[async_trait]
impl outpost::Programs for Programs {
    async fn add(&self, t: TenantId, by: &Origin, new: NewProgram<'_>) -> Result<String> {
        let id = new.host.replace(['[', ']'], "").replace(':', "-");
        let id = id.trim_start_matches('-').to_owned();
        let program = New {
            id: id.clone(),
            settings: Settings {
                name: new.name.to_owned(),
                icon: String::new(),
                redirects: vec![format!("{}/.idp/callback", new.origin)],
                after_logout: vec![format!("{}/", new.origin)],
                backchannel_logout: None,
                algorithm: Algorithm::Es256,
                pkce_optional: false,
                may_type: false,
                may_move: false,
            },
            proof: Proof::Key,
            everybody: false,
        };
        match self.0.create(t, by, program, Some(new.key)).await {
            Err(e) if e.kind() == Some(Kind::Exists) => {
                let text =
                    format!("there is a program {id} already; remove it, or connect it instead");
                Err(refusal(Kind::Exists, text))
            }
            done => done.map(|_| id),
        }
    }

    async fn remove(&self, t: TenantId, by: &Origin, id: &str) -> Result<()> {
        self.0.remove(t, by, id).await
    }
}

fn unknown(text: &'static str) -> Failure {
    let code = "invalid_token";
    Failure::Problem(Problem { code, text })
}

/// Which key signed this request, if idp knows it or the line it brings. Anybody
/// can make keys: of the others nothing is written down.
async fn proven(
    (provider, outposts): (&provider::Service, &Service),
    t: TenantId,
    knock: &Knock<'_>,
) -> std::result::Result<String, Failure> {
    let now = crate::now();
    let (key, once) = provider.proven(knock, now)?;
    if !outposts.knows(t, &key, knock.pairing).await? {
        return Err(unknown("no outpost has this key, and the line is not open"));
    }
    provider.first_time(t, &once, now).await?;
    Ok(key)
}

/// Takes in an outpost that brings its line, or says again who it is.
pub async fn join(
    of: (&provider::Service, &Service),
    t: TenantId,
    knock: &Knock<'_>,
    redirects: &[String],
) -> std::result::Result<Value, Failure> {
    let key = proven(of, t, knock).await?;
    let joined = of.1.join(t, &key, knock.pairing, knock.from).await?;
    let joined = joined.ok_or(unknown("the line is not open"))?;
    let o = joined.data();
    Ok(json!({
        "client_id": format!("outpost:{}", o.id),
        "client_id_issued_at": o.made_at.unix_timestamp(),
        "client_name": o.name,
        // The outpost looks whether its own are among them.
        "redirect_uris": redirects,
        "token_endpoint_auth_method": "private_key_jwt",
    }))
}

#[derive(Clone)]
pub struct Handler {
    pub outposts: Arc<Service>,
    pub provider: Arc<provider::Service>,
    pub bell: Bell,
    pub waiting: Waiting,
    /// In development also at the public address.
    pub everywhere: bool,
}

/// Needs a [`Site`], an [`Asked`] and a [`Caller`].
pub fn router(h: Handler) -> Router {
    Router::new().route(HOSTS, post(hosts)).with_state(h)
}

/// What an outpost says when it asks for its hosts.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Question {
    have: Option<String>,
    wait: u64,
    software_version: String,
}

fn at(text: &str) -> Option<At> {
    let (epoch, version) = text.split_once('.')?;
    Some(At {
        epoch: epoch.parse().ok()?,
        version: version.parse().ok()?,
    })
}

async fn hosts(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
    Extension(Caller(from)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(h.everywhere, inside.as_ref()) {
        return res;
    }
    let (head, body) = req.into_parts();
    let done = async {
        let wrong = |text| {
            let code = "invalid_request";
            Failure::Problem(Problem { code, text })
        };
        let body = to_bytes(body, MAX).await;
        let body = body.map_err(|_| wrong("a question has 4 kB at most"))?;
        let q: Question = match body.is_empty() {
            true => Question::default(),
            false => serde_json::from_slice(&body)
                .map_err(|_| wrong("the body is no JSON object of a question"))?,
        };
        let has = match q.have.as_deref() {
            Some(text) => Some(at(text).ok_or(wrong("have is no version"))?),
            None => None,
        };
        let knock = Knock {
            at: &format!("{asked}{HOSTS}"),
            proof: one(&head.headers, "dpop").unwrap_or_default(),
            pairing: None,
            from: &from,
        };
        let key = proven((&h.provider, &h.outposts), site.tenant, &knock).await?;
        let wait = Duration::from_secs(q.wait.min(MAX_WAIT));
        told(&h, (site.tenant, key), (has, &q.software_version), wait).await
    };
    done.await.unwrap_or_else(|f| match f {
        Failure::Problem(p) if p.code == "invalid_token" => {
            let body = json!({ "error": p.code, "error_description": p.text });
            answer(StatusCode::UNAUTHORIZED, &body)
        }
        f => refused(f),
    })
}

async fn told(
    h: &Handler,
    of: (TenantId, String),
    (has, software): (Option<At>, &str),
    wait: Duration,
) -> std::result::Result<Response, Failure> {
    let until = Instant::now() + wait;
    let _place = if wait.is_zero() {
        None
    } else {
        match Place::take(&h.waiting, of.clone()) {
            None => {
                let body = json!({ "error": "too many questions of this outpost wait already" });
                return Ok(answer(StatusCode::TOO_MANY_REQUESTS, &body));
            }
            place => place,
        }
    };
    // Before the first look, so that nothing falls in between.
    let mut ear = h.bell.ear();
    let (t, key) = (of.0, of.1.as_str());
    loop {
        match h.outposts.tell(t, key, has, software).await? {
            Told::New(at, picture) => return Ok(answer(StatusCode::OK, &written(at, &picture))),
            Told::Same(_) => {}
            // It was removed while it waited.
            Told::Unknown => return Err(unknown("no outpost has this key")),
        }
        if !ear.hears(t, until).await {
            let headers = [(header::CACHE_CONTROL, "no-store")];
            return Ok((StatusCode::NO_CONTENT, headers).into_response());
        }
    }
}

fn written(at: At, picture: &Picture) -> Value {
    let hosts = picture.hosts.iter().map(|(h, people)| {
        let names = &h.headers;
        let names = [
            ("user", &names.user),
            ("name", &names.name),
            ("email", &names.email),
            ("groups", &names.groups),
        ];
        let names = names.into_iter().filter(|(_, name)| !name.is_empty());
        let names: Map<String, Value> =
            names.map(|(n, name)| (n.to_owned(), json!(name))).collect();
        let people = people.iter().map(|p| {
            let all = json!({
                "user": p.user(),
                "name": p.name,
                "email": p.email,
                "groups": p.groups,
            });
            (p.id.to_string(), all)
        });
        let free: Vec<&str> = h.free.iter().map(outpost::Free::text).collect();
        json!({
            "client_id": h.program,
            "host": h.host,
            "name": h.name,
            "free": free,
            "headers": names,
            "sensitive": h.sensitive,
            "people": people.collect::<Map<_, _>>(),
        })
    });
    json!({
        "epoch": at.epoch,
        "version": at.version,
        "id": picture.id.to_string(),
        "name": picture.name,
        "hosts": hosts.collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use idp_core::kernel::{Time, Uuid};
    use idp_core::keys::{Maker, Pair};
    use idp_core::outpost::{Headers, Settings as Guarding};
    use tower::ServiceExt;

    use super::*;
    use crate::Parts;
    use crate::config::Config;
    use crate::db::testdb;
    use crate::seal::Keys;
    use crate::sign::{Generator, proof};

    const AT: &str = "https://id.internal:8861";

    struct World {
        parts: Parts,
        app: Router,
        t: TenantId,
    }

    impl World {
        async fn new(db: crate::db::Db) -> World {
            let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "unused".into()));
            let cfg = cfg.unwrap();
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            db.check_key(&keys).await.unwrap();
            let parts = Parts::new(&cfg, db, keys).await.unwrap();
            let (me, tenants) = (Origin::command(), &parts.sites.tenants);
            let made = tenants.create(&me, "id.test", Some("id.internal:8861"), "T");
            let t = made.await.unwrap().id;
            let app = parts.router(&cfg, None);
            World { parts, app, t }
        }

        /// Asks at the internal address, or at the public one.
        async fn send(
            &self,
            inside: bool,
            (path, proof, key): (&str, &str, Option<&str>),
            body: &Value,
        ) -> (u16, Value) {
            let host = if inside {
                "id.internal:8861"
            } else {
                "id.test"
            };
            let mut req = Request::post(path)
                .header("host", host)
                .header("dpop", proof);
            if let Some(key) = key {
                req = req.header("authorization", format!("Bearer {key}"));
            }
            let mut req = req.body(Body::from(body.to_string())).unwrap();
            if inside {
                req.extensions_mut().insert(Inside);
            }
            let res = self.app.clone().oneshot(req).await.unwrap();
            let status = res.status().as_u16();
            let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
            (status, serde_json::from_slice(&body).unwrap_or_default())
        }

        async fn join(&self, own: &Pair, key: Option<&str>) -> (u16, String) {
            let body = json!({
                "software_id": SOFTWARE,
                "software_version": "1.4.0",
                "redirect_uris": ["https://outpost.invalid/"],
            });
            let path = "/oauth/register";
            let (status, body) = self.send(true, (path, &fresh(own, path), key), &body).await;
            let word = body.get("client_id").or(body.get("error")).cloned();
            (status, word.unwrap().as_str().unwrap().to_owned())
        }

        async fn asks(&self, own: &Pair, question: &Value) -> (u16, Value) {
            self.send(true, (HOSTS, &fresh(own, HOSTS), None), question)
                .await
        }
    }

    async fn pair() -> Pair {
        Generator.make(Algorithm::Es256).await.unwrap()
    }

    fn signed(own: &Pair, at: &str, now: Time) -> String {
        let jti = Uuid::now_v7().to_string();
        let claims = json!({ "htm": "POST", "htu": at, "iat": now.unix_timestamp(), "jti": jti });
        proof("dpop+jwt", &own.public, own, &claims)
    }

    fn fresh(own: &Pair, path: &str) -> String {
        signed(own, &format!("{AT}{path}"), crate::now())
    }

    fn guarding() -> Guarding {
        Guarding {
            free: vec!["/health".into(), "/api/*".into()],
            headers: Headers {
                user: "Remote-User".into(),
                ..Headers::default()
            },
            sensitive: false,
        }
    }

    /// The line works once, and only for an outpost; with its key the outpost
    /// learns what it guards, and a stranger nothing (T20).
    #[tokio::test]
    async fn an_outpost_joins_and_hears_of_its_hosts() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (outposts, me) = (&w.parts.outposts, Origin::command());
            let (own, other) = (pair().await, pair().await);
            let (o, key) = outposts.add(w.t, &me, " home ").await.unwrap();
            let id = o.data().id;
            let early = outposts
                .guard(w.t, &me, id, ("Wiki", "wiki.test"), guarding())
                .await;
            assert_eq!(early.err().and_then(|e| e.kind()), Some(Kind::Precondition));

            let no = (401, "invalid_token".to_owned());
            assert_eq!(w.asks(&own, &json!({})).await.0, 401);
            assert_eq!(w.join(&own, None).await, no);
            assert_eq!(w.join(&own, Some("idpp_wrong")).await, no);
            // A program cannot use the line.
            let program = json!({
                "software_id": "wiki", "redirect_uris": ["https://wiki.test/back"],
                "token_endpoint_auth_method": "private_key_jwt",
                "jwks": { "keys": [serde_json::from_str::<Value>(&own.public).unwrap()] },
            });
            let path = "/oauth/register";
            let asked = (path, &*fresh(&own, path), Some(&*key));
            assert_eq!(w.send(true, asked, &program).await.0, 401);

            let yes = (201, format!("outpost:{id}"));
            assert_eq!(w.join(&own, Some(&key)).await, yes);
            // The answer was lost: the same again, with and without the line.
            assert_eq!(w.join(&own, Some(&key)).await, yes);
            assert_eq!(w.join(&own, None).await, yes);
            assert_eq!(w.join(&other, Some(&key)).await, no);

            let (status, first) = w.asks(&own, &json!({ "software_version": "1.4.0" })).await;
            assert_eq!(
                (status, &first["name"], &first["hosts"]),
                (200, &json!("home"), &json!([]))
            );
            let host = ("Wiki", "https://WIKI.test/");
            let program = outposts
                .guard(w.t, &me, id, host, guarding())
                .await
                .unwrap();
            assert_eq!(program, "wiki.test");
            for bad in ["wiki.test", "https://wiki.test:443"] {
                let twice = outposts
                    .guard(w.t, &me, id, ("Wiki", bad), guarding())
                    .await;
                assert_eq!(twice.err().and_then(|e| e.kind()), Some(Kind::Exists));
            }
            let c = w.parts.provider.program(w.t, &program).await.unwrap();
            let c = c.data();
            assert_eq!(c.redirects, ["https://wiki.test/.idp/callback"]);
            assert_eq!(c.after_logout, ["https://wiki.test/"]);
            assert!(
                !c.everybody && c.allowed.is_empty(),
                "nobody may use it yet"
            );

            let (_, told) = w.asks(&own, &json!({})).await;
            let expected = json!([{
                "client_id": "wiki.test", "host": "wiki.test", "name": "Wiki",
                "free": ["/health", "/api/*"], "headers": { "user": "Remote-User" },
                "sensitive": false, "people": {},
            }]);
            assert_eq!(told["hosts"], expected);
            let have = format!("{}.{}", told["epoch"], told["version"]);
            assert_eq!(w.asks(&own, &json!({ "have": have })).await.0, 204);

            // It is told at once, while it waits.
            let waits = json!({ "have": have, "wait": 20 });
            let since = Instant::now();
            let taken_away = async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                outposts.leave(w.t, &me, id, &program).await.unwrap();
            };
            let listening = tokio::spawn({
                let (bell, db) = (w.parts.bells[1].clone(), w.parts.db.clone());
                async move { bell.listen(&db).await }
            });
            let ((status, told), ()) = tokio::join!(w.asks(&own, &waits), taken_away);
            assert_eq!((status, &told["hosts"]), (200, &json!([])));
            assert!(
                since.elapsed() < Duration::from_secs(5),
                "{:?}",
                since.elapsed()
            );
            w.parts.bells[1].stop();
            listening.abort();

            // Another machine takes its place.
            let (_, key) = outposts.new_line(w.t, &me, id).await.unwrap();
            assert_eq!(w.join(&other, Some(&key)).await, yes);
            assert_eq!(w.asks(&own, &json!({})).await.0, 401);
            assert_eq!(w.asks(&other, &json!({})).await.0, 200);
            outposts.remove(w.t, &me, id).await.unwrap();
            assert_eq!(w.asks(&other, &json!({})).await.0, 401);
        })
        .await;
    }

    /// Only with a proof for this question, once, and only at the internal
    /// address (T7, T20).
    #[tokio::test]
    async fn a_question_needs_a_proof_of_its_own() {
        testdb::with(async |db| {
            let w = World::new(db).await;
            let (own, other) = (pair().await, pair().await);
            let (o, key) = w
                .parts
                .outposts
                .add(w.t, &Origin::command(), "home")
                .await
                .unwrap();
            assert_eq!(w.join(&own, Some(&key)).await.0, 201);
            let all = json!({});
            let now = crate::now();
            let here = format!("{AT}{HOSTS}");
            let old = signed(&own, &here, now - idp_core::kernel::Duration::seconds(62));
            let elsewhere = fresh(&own, "/oauth/register");
            let claims =
                json!({ "htm": "POST", "htu": here, "iat": now.unix_timestamp(), "jti": "x" });
            let foreign = proof("dpop+jwt", &own.public, &other, &claims);
            for bad in ["", &old, &elsewhere, &foreign] {
                let (status, body) = w.send(true, (HOSTS, bad, None), &all).await;
                assert_eq!(
                    (status, &body["error"]),
                    (400, &json!("invalid_dpop_proof"))
                );
            }
            let once = fresh(&own, HOSTS);
            assert_eq!(w.send(true, (HOSTS, &once, None), &all).await.0, 200);
            assert_eq!(w.send(true, (HOSTS, &once, None), &all).await.0, 400);
            assert_eq!(
                w.send(false, (HOSTS, &fresh(&own, HOSTS), None), &all)
                    .await
                    .0,
                404
            );
            for bad in [json!({ "have": "7" }), json!([1]), json!("x".repeat(MAX))] {
                assert_eq!(w.asks(&own, &bad).await.0, 400);
            }

            // Its key is good for its hosts, and for no other program (FR-408).
            let me = Origin::command();
            let host = ("Wiki", "wiki.test");
            let id = o.data().id;
            w.parts
                .outposts
                .guard(w.t, &me, id, host, guarding())
                .await
                .unwrap();
            let settings = Settings {
                name: "Notes".into(),
                icon: String::new(),
                redirects: vec!["https://notes.test/back".into()],
                after_logout: vec![],
                backchannel_logout: None,
                algorithm: Algorithm::Es256,
                pkce_optional: false,
                may_type: false,
                may_move: false,
            };
            let new = New {
                id: "notes".into(),
                settings,
                proof: Proof::Key,
                everybody: true,
            };
            w.parts
                .provider
                .create(w.t, &me, new, Some(&other.public))
                .await
                .unwrap();
            for (client, status) in [("wiki.test", 200), ("notes", 401)] {
                let claims = json!({
                    "iss": client, "sub": client, "aud": "https://id.test", "jti": Uuid::now_v7(),
                    "iat": now.unix_timestamp(), "exp": now.unix_timestamp() + 60,
                });
                let form = form_urlencoded(&[
                    ("grant_type", "client_credentials"),
                    ("scope", "ssf.read"),
                    ("client_id", client),
                    (
                        "client_assertion_type",
                        "urn:ietf:params:oauth:client-assertion-type:jwt-bearer",
                    ),
                    (
                        "client_assertion",
                        &proof("JWT", &own.public, &own, &claims),
                    ),
                ]);
                let mut req = Request::post("/oauth/token")
                    .header("host", "id.internal:8861")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(form))
                    .unwrap();
                req.extensions_mut().insert(Inside);
                let res = w.app.clone().oneshot(req).await.unwrap();
                assert_eq!(res.status().as_u16(), status, "{client}");
            }
        })
        .await;
    }

    fn form_urlencoded(all: &[(&str, &str)]) -> String {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.extend_pairs(all).finish()
    }
}
