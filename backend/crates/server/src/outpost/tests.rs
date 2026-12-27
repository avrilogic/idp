//! An outpost out of its file, without idp: everything it answers by itself; and
//! the way to idp's internal address. The sign-in is in
//! `webui/tests/api/outposts.test.ts`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, Uri};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use idp_core::kernel::{Origin, Uuid};
use idp_core::outpost::Settings as Guarding;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt;

use super::guarded::{Outpost, hash};
use super::guide::{Guide, clock};
use super::run::{about, router};
use super::state::{Slot, State, Told};
use crate::Parts;
use crate::config::Config;
use crate::db::testdb;
use crate::inside::Server;
use crate::seal::Keys;

const MINUTES: i64 = 60;
const HOURS: i64 = 60 * MINUTES;

struct Place {
    dir: PathBuf,
    outpost: Arc<Outpost>,
    app: Router,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Ada, and `more` others.
fn sub(i: usize) -> String {
    if i == 0 {
        "ada".into()
    } else {
        format!("p{i}")
    }
}

fn cookie(host: &str, i: usize) -> String {
    format!("cookie-of-{host}-{i}")
}

/// What stands in the file of an outpost with two hosts that heard of idp so many
/// seconds ago.
fn kept(silent: i64, people: usize) -> Value {
    let key = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
    let key = URL_SAFE_NO_PAD.encode(key.to_pkcs8v1().unwrap().as_ref());
    let own = json!({ "format": 1, "now": {
        // Nobody listens there.
        "line": "http://localhost:9/#", "key": key, "client_id": "outpost:1", "ca": "",
        "redirect": "https://outpost.invalid/",
    }});
    let all = || 0..people;
    let known: serde_json::Map<_, _> = all()
        .map(|i| {
            let groups = if i == 0 { &["family", "a, b"][..] } else { &[] };
            let who = json!({ "user": sub(i), "name": "Ada Jürgens", "email": "ada@a.test", "groups": groups });
            (sub(i), who)
        })
        .collect();
    let host = |name: &str, sensitive: bool| {
        json!({
            "client_id": name, "host": format!("{name}.test"), "name": name, "sensitive": sensitive,
            "free": ["/health", "/api/*"], "headers": { "user": "Remote-User" }, "people": known,
        })
    };
    let at = clock() - silent;
    let watch = |name: &str| {
        let sessions: serde_json::Map<_, _> = all()
            .map(|i| {
                let one = json!({ "state": "live", "since": at, "sub": sub(i) });
                (format!("{name}-{i}"), one)
            })
            .collect();
        json!({
            "format": 1, "issuer": "http://localhost:9", "program": name, "stream": "s",
            "epoch": 7, "number": 1, "fresh_at": at, "compared_at": at, "sessions": sessions,
            "accounts": {},
        })
        .to_string()
    };
    let sessions: serde_json::Map<_, _> = ["wiki", "bank"]
        .into_iter()
        .flat_map(|name| all().map(move |i| (name, i)))
        .map(|(name, i)| {
            let one = json!({ "program": name, "sid": format!("{name}-{i}"), "sub": sub(i), "since": at });
            (hash(&cookie(name, i)), one)
        })
        .collect();
    json!({
        "format": 1, "own": own.to_string(), "of": "outpost:1 at http://localhost:9",
        "told_at": at,
        "told": { "epoch": 7, "version": 3, "name": "home", "hosts": [host("wiki", false), host("bank", true)] },
        "watches": { "wiki": watch("wiki"), "bank": watch("bank") },
        "sessions": sessions,
    })
}

impl Place {
    async fn new(kept: &Value) -> Place {
        Place::with(kept, None).await
    }

    async fn with(kept: &Value, line: Option<&str>) -> Place {
        let dir = std::env::temp_dir().join(format!("idp-{}", Uuid::now_v7()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("outpost.json");
        std::fs::write(&file, kept.to_string()).unwrap();
        let state = Arc::new(State::open(&file).unwrap());
        let slot = Slot {
            state: state.clone(),
            of: None,
        };
        let joins = idp_kit::Idp::open(line, about(), slot, super::guarded::log("test"));
        let outpost = Outpost::open(state, joins.await.unwrap()).await;
        let outpost = Arc::new(outpost.unwrap());
        let app = router(&outpost);
        Place { dir, outpost, app }
    }

    async fn ask(&self, path: &str, headers: &[(&str, &str)]) -> (u16, HeaderMap, String) {
        let mut req = Request::get(path);
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        let res = self.app.clone().oneshot(req.body(Body::empty()).unwrap());
        let res = res.await.unwrap();
        let (status, headers) = (res.status().as_u16(), res.headers().clone());
        let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    /// As a browser comes to a host behind Caddy or Traefik.
    async fn caddy(&self, host: &str, path: &str, cookie: &str) -> (u16, HeaderMap) {
        let cookie = format!("a=b; __Host-idp_outpost={cookie}");
        let headers = [
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", host),
            ("x-forwarded-uri", path),
            ("x-forwarded-method", "GET"),
            ("sec-fetch-mode", "navigate"),
            ("cookie", &cookie),
        ];
        let (status, headers, _) = self.ask("/auth/forward", &headers).await;
        (status, headers)
    }

    /// The same behind nginx.
    async fn nginx(&self, address: &str, cookie: &str) -> (u16, HeaderMap) {
        let cookie = format!("__Host-idp_outpost={cookie}");
        let headers = [
            ("x-original-url", address),
            ("x-original-method", "GET"),
            ("accept", "text/html,*/*"),
            ("cookie", &cookie),
        ];
        let (status, headers, _) = self.ask("/auth/nginx", &headers).await;
        (status, headers)
    }
}

fn text(headers: &HeaderMap, name: &str) -> String {
    let value = headers
        .get(name)
        .unwrap_or_else(|| panic!("{name} is missing"));
    String::from_utf8(value.as_bytes().to_vec()).unwrap()
}

/// Every name is in every answer, so that a proxy has something to put in the
/// place of what the client sent (T22).
#[tokio::test]
async fn an_app_hears_who_is_there() {
    let p = Place::new(&kept(5, 1)).await;
    let (status, headers) = p.caddy("wiki.test", "/page?a=b", "cookie-of-wiki-0").await;
    assert_eq!(status, 200);
    for (name, value) in [
        ("x-idp-id", "ada"),
        ("x-idp-user", "ada"),
        ("remote-user", "ada"),
        ("x-idp-name", "Ada Jürgens"),
        ("x-idp-email", "ada@a.test"),
        ("x-idp-groups", "family,a  b"),
    ] {
        assert_eq!(text(&headers, name), value, "{name}");
    }
    let (status, nginx) = p
        .nginx("https://wiki.test/page?a=b", "cookie-of-wiki-0")
        .await;
    assert_eq!((status, text(&nginx, "x-idp-user")), (200, "ada".into()));

    // A token for this host, that an app checks with the keys at its own address.
    let (_, _, keys) = p.ask("/.idp/keys", &[]).await;
    let keys: JwkSet = serde_json::from_str(&keys).unwrap();
    let token = text(&headers, "x-idp-assertion");
    let head = jsonwebtoken::decode_header(&token).unwrap();
    assert_eq!(head.typ.as_deref(), Some("idp-host+jwt"));
    let key = DecodingKey::from_jwk(keys.find(&head.kid.unwrap()).unwrap()).unwrap();
    let check = |host: &str| {
        let mut rules = Validation::new(Algorithm::ES256);
        rules.set_audience(&[host]);
        rules.set_issuer(&[format!("{host}/.idp")]);
        jsonwebtoken::decode::<Value>(&token, &key, &rules)
    };
    let claims = check("https://wiki.test").unwrap().claims;
    assert_eq!(
        (&claims["sub"], &claims["groups"][1]),
        (&json!("ada"), &json!("a, b"))
    );
    let length = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
    assert_eq!(length, 60);
    assert!(check("https://bank.test").is_err(), "it is for one host");

    // Free, and nobody is there.
    for (status, headers) in [
        p.caddy("wiki.test", "/health", "").await,
        p.nginx("https://wiki.test/api/x", "").await,
    ] {
        assert_eq!(status, 200);
        for name in ["id", "user", "name", "email", "groups", "assertion"] {
            assert_eq!(text(&headers, &format!("x-idp-{name}")), "");
        }
        assert_eq!(text(&headers, "remote-user"), "");
    }
    // Whoever is signed in is known there, too.
    let (_, headers) = p.caddy("wiki.test", "/health", "cookie-of-wiki-0").await;
    assert_eq!(text(&headers, "x-idp-user"), "ada");
}

/// Each address reads the headers of its proxy, each once.
#[tokio::test]
async fn whoever_is_not_signed_in() {
    let p = Place::new(&kept(5, 1)).await;
    let to = "https://wiki.test/.idp/start?to=%2Fpage%3Fa%3Db";
    let (status, headers) = p.nginx("https://wiki.test/page?a=b", "stranger").await;
    assert_eq!((status, text(&headers, "x-idp-location")), (401, to.into()));
    let (status, headers) = p.caddy("WIKI.test:443", "/page?a=b", "").await;
    assert_eq!((status, text(&headers, "location")), (302, to.into()));

    // A cookie opens the host it was made for, and no other (T20).
    assert_eq!(p.caddy("bank.test", "/", "cookie-of-wiki-0").await.0, 302);
    assert_eq!(p.caddy("bank.test", "/", "cookie-of-bank-0").await.0, 200);
    // Without encryption no cookie counts.
    let (status, _) = p.nginx("http://wiki.test/", "cookie-of-wiki-0").await;
    assert_eq!(status, 401);
    assert_eq!(
        p.caddy("other.test", "/health", "cookie-of-wiki-0").await.0,
        403
    );
    assert_eq!(
        p.nginx("https://other.test/", "cookie-of-wiki-0").await.0,
        403
    );

    let caddy = |method: &'static str, more: &[(&'static str, &'static str)]| {
        let mut headers = vec![
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "wiki.test"),
            ("x-forwarded-uri", "/"),
            ("x-forwarded-method", method),
        ];
        headers.extend(more);
        headers
    };
    let status = async |path: &str, headers: Vec<_>| p.ask(path, &headers).await.0;
    // A script cannot follow anybody to a sign-in.
    for headers in [
        caddy(
            "GET",
            &[("sec-fetch-mode", "cors"), ("accept", "text/html")],
        ),
        caddy("GET", &[("accept", "application/json")]),
        caddy("POST", &[("sec-fetch-mode", "navigate")]),
    ] {
        assert_eq!(status("/auth/forward", headers).await, 401);
    }
    let html = ("accept", "text/html");
    assert_eq!(status("/auth/forward", caddy("GET", &[html])).await, 302);
    for (path, headers) in [
        ("/auth/nginx", caddy("GET", &[])),
        ("/auth/forward", vec![]),
        (
            "/auth/forward",
            caddy("GET", &[("x-forwarded-host", "bank.test")]),
        ),
        (
            "/auth/forward",
            caddy("GET", &[("x-forwarded-uri", "/health")]),
        ),
        (
            "/auth/nginx",
            vec![("x-original-url", "https://wiki.test/health")],
        ),
        (
            "/auth/nginx",
            vec![
                ("x-original-url", "wiki.test/health"),
                ("x-original-method", "GET"),
            ],
        ),
    ] {
        assert_eq!(status(path, headers).await, 400);
    }
    // What nginx is not told about does not count there: somebody else may say it.
    let mut both = caddy("GET", &[]);
    both[2].1 = "/health";
    both.extend([
        ("x-original-url", "https://wiki.test/"),
        ("x-original-method", "GET"),
    ]);
    assert_eq!(status("/auth/nginx", both).await, 401);
}

/// `X-Idp_User` reaches an app behind CGI, WSGI or PHP as `X-Idp-User`, and a
/// proxy that takes away the one leaves the other (T22).
#[tokio::test]
async fn nobody_says_themselves_who_they_are() {
    let p = Place::new(&kept(5, 1)).await;
    let ask = async |path: &str, name: &str| {
        let nginx = format!("https://wiki.test{path}");
        let asks = [
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "wiki.test"),
            ("x-forwarded-uri", path),
            ("x-forwarded-method", "GET"),
            ("x-original-url", &nginx),
            ("x-original-method", "GET"),
            ("cookie", "__Host-idp_outpost=cookie-of-wiki-0"),
            (name, "admin"),
        ];
        let (forward, ..) = p.ask("/auth/forward", &asks).await;
        assert_eq!(p.ask("/auth/nginx", &asks).await.0, forward, "{name}");
        forward
    };
    for path in ["/", "/health"] {
        for name in [
            "X_Idp_User",
            "X-Idp_User",
            "x_idp-user",
            "X.Idp.User",
            "X-Idp_Groups",
            "X-Idp_Assertion",
            // The name of its own that this host has.
            "Remote_User",
        ] {
            assert_eq!(ask(path, name).await, 400, "{name} at {path}");
        }
        // The proxy replaces these; the others mean nothing.
        for name in ["X-Idp-User", "Remote-User", "X_Request_Id", "Remote_Groups"] {
            assert_eq!(ask(path, name).await, 200, "{name} at {path}");
        }
    }
}

/// What is free is said about the path as it came; the rest is in the core.
#[tokio::test]
async fn nobody_cleans_a_path_on_the_way() {
    let p = Place::new(&kept(5, 1)).await;
    for path in ["/health", "/health?a=../b", "/api/a/b", "/%68ealth"] {
        assert_eq!(p.caddy("wiki.test", path, "").await.0, 200, "{path}");
        let address = format!("https://wiki.test{path}");
        assert_eq!(p.nginx(&address, "").await.0, 200, "{path}");
    }
    for path in [
        "/admin/../health",
        "/health/../admin",
        "/api/%2e%2e/admin",
        "/api//admin",
        "/api/..%2fadmin",
        "/api/%252e%252e/admin",
        "/api/a;/../../admin",
        "//health",
        "/health/",
        "/api/%zz",
    ] {
        assert_eq!(p.caddy("wiki.test", path, "").await.0, 302, "{path}");
        let address = format!("https://wiki.test{path}");
        assert_eq!(p.nginx(&address, "").await.0, 401, "{path}");
    }
}

/// Without idp a session goes on for a day, and for a quarter of an hour where it
/// matters (T21).
#[tokio::test]
async fn an_outpost_that_is_cut_off_closes() {
    for (silent, wiki, bank) in [
        (14 * MINUTES, 200, 200),
        (16 * MINUTES, 200, 503),
        (23 * HOURS, 200, 503),
        (25 * HOURS, 503, 503),
    ] {
        // It hears nothing at all, or of its sessions and not of its hosts.
        let mut hosts_alone = kept(5, 1);
        hosts_alone["told_at"] = json!(clock() - silent);
        for kept in [kept(silent, 1), hosts_alone] {
            let p = Place::new(&kept).await;
            let status = async |name: &str| {
                let host = format!("{name}.test");
                p.caddy(&host, "/", &cookie(name, 0)).await.0
            };
            assert_eq!((status("wiki").await, status("bank").await), (wiki, bank));
            // What is free needs nobody.
            assert_eq!(
                p.caddy("bank.test", "/health", "cookie-of-bank-0").await.0,
                200
            );
        }
    }
    // Once idp says that nothing has changed, it goes on. The file is not written
    // for each of these answers.
    let mut old = kept(5, 1);
    old["told_at"] = json!(clock() - 25 * HOURS);
    let p = Place::new(&old).await;
    let now = clock();
    for at in [now, now + 59] {
        p.outpost.right_as_of(at).await.unwrap();
        assert_eq!(p.outpost.state.now().told_at, now);
    }
    assert_eq!(p.caddy("bank.test", "/", "cookie-of-bank-0").await.0, 200);
    p.outpost.right_as_of(now + 60).await.unwrap();
    assert_eq!(p.outpost.state.now().told_at, now + 60);
    // One that has not joined yet lets nobody in, not even to what is free.
    let p = Place::new(&json!({ "format": 1 })).await;
    assert_eq!(p.caddy("wiki.test", "/health", "").await.0, 503);
    let on_the_way = [
        ("x-forwarded-proto", "https"),
        ("x-forwarded-host", "wiki.test"),
    ];
    assert_eq!(p.ask("/.idp/start", &on_the_way).await.0, 503);
}

/// What idp says about the hosts counts at once, and nothing older ever again
/// (T23); an outpost that idp does not know any more is closed (T20).
#[tokio::test]
async fn what_idp_says_about_the_hosts() {
    let p = Place::new(&kept(5, 2)).await;
    let told = p.outpost.state.now().told.clone().unwrap();
    let changed = |epoch, version, change: fn(&mut Told)| {
        let mut told = told.clone();
        (told.epoch, told.version) = (epoch, version);
        change(&mut told);
        told
    };
    let wiki = async |i| p.caddy("wiki.test", "/", &cookie("wiki", i)).await.0;
    let nobody = |t: &mut Told| {
        t.hosts[0].people.remove("ada");
    };
    for old in [(6, 9), (7, 2), (7, 3)] {
        p.outpost.take(changed(old.0, old.1, nobody)).await.unwrap();
        assert_eq!(wiki(0).await, 200, "{old:?}");
    }
    p.outpost.take(changed(7, 4, nobody)).await.unwrap();
    assert_eq!((wiki(0).await, wiki(1).await), (302, 200));

    // A host that is taken away takes its sessions along.
    let gone = changed(8, 1, |t| {
        t.hosts.remove(0);
    });
    p.outpost.take(gone).await.unwrap();
    assert_eq!(p.caddy("wiki.test", "/", "cookie-of-wiki-1").await.0, 403);
    assert_eq!(p.caddy("bank.test", "/", "cookie-of-bank-1").await.0, 200);
    let file = std::fs::read_to_string(p.dir.join("outpost.json")).unwrap();
    assert!(!file.contains("wiki"), "{file}");

    p.outpost.forget_all().await.unwrap();
    assert_eq!(p.caddy("bank.test", "/", "cookie-of-bank-1").await.0, 503);
    let file = std::fs::read_to_string(p.dir.join("outpost.json")).unwrap();
    assert!(!file.contains("bank") && !file.contains("ada"), "{file}");
}

/// An idp of the test: how it answers at its address, by the path. Returns the
/// address.
async fn idp(
    answer: impl Fn(&str, &str) -> (u16, Value) + Clone + Send + Sync + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("localhost:{}", listener.local_addr().unwrap().port());
    let here = at.clone();
    let answer = async move |uri: Uri| {
        let (status, body) = answer(&here, uri.path());
        if status == 204 {
            // As one that waits for something new.
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        (StatusCode::from_u16(status).unwrap(), body.to_string())
    };
    tokio::spawn(async move { axum::serve(listener, Router::new().fallback(answer)).await });
    at
}

/// An outpost that listens to this idp.
async fn listens(at: &str) -> Place {
    let kept = kept(5, 1).to_string().replace("localhost:9", at);
    let p = Place::new(&serde_json::from_str(&kept).unwrap()).await;
    let outpost = p.outpost.clone();
    tokio::spawn(async move { outpost.listen().await });
    p
}

/// An idp that went back to an older state is asked with pauses like one that is
/// away, and what it says does not count as news (T21, T23).
#[tokio::test]
async fn an_older_idp_is_not_heard() {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let at = idp(move |_, path| match path {
        "/outpost/hosts" => {
            count.fetch_add(1, Ordering::Relaxed);
            let told = json!({ "epoch": 7, "version": 2, "name": "home", "hosts": [] });
            (200, told)
        }
        _ => (503, json!({})),
    })
    .await;
    let p = listens(&at).await;
    let before = p.outpost.state.now();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let asked = asked.load(Ordering::Relaxed);
    assert!((1..=3).contains(&asked), "asked {asked} times");
    assert_eq!(p.outpost.state.now().told_at, before.told_at);
    assert_eq!(p.caddy("wiki.test", "/", "cookie-of-wiki-0").await.0, 200);
}

/// The kit gives a program up that idp does not know. One that idp names among
/// the hosts is tried again, without a restart.
#[tokio::test]
async fn a_host_that_was_refused_comes_back() {
    let refuses = Arc::new(AtomicBool::new(true));
    let says = refuses.clone();
    let at = idp(move |at, path| match (path, says.load(Ordering::Relaxed)) {
        ("/outpost/hosts", true) => (503, json!({})),
        ("/.well-known/ssf-configuration", _) => {
            let at = format!("http://{at}");
            let its = json!({
                "issuer": at, "jwks_uri": format!("{at}/keys"), "poll_endpoint": format!("{at}/poll"),
                "comparison_endpoint": format!("{at}/compare"),
            });
            (200, its)
        }
        (_, true) => (401, json!({ "error": "invalid_client" })),
        _ => (204, json!({})),
    })
    .await;
    let p = listens(&at).await;
    let there = || p.outpost.host("wiki.test").unwrap().provider().is_some();
    assert!(there());
    let until = async |is: bool| {
        for _ in 0..1200 {
            if there() == is {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("waited a minute until it is {is}");
    };
    until(false).await;
    refuses.store(false, Ordering::Relaxed);
    until(true).await;
}

/// Sixty seconds of work of a busy proxy, in a build without optimisation
/// (FR-404).
#[tokio::test]
async fn ten_thousand_sessions() {
    let p = Place::new(&kept(5, 10_000)).await;
    let mut took = vec![];
    for i in (0..10_000).step_by(50) {
        let began = Instant::now();
        let (status, _) = p.caddy("wiki.test", "/page", &cookie("wiki", i)).await;
        took.push(began.elapsed());
        assert_eq!(status, 200);
    }
    took.sort();
    let (middle, late) = (took[took.len() / 2], took[took.len() * 95 / 100]);
    println!("half of them within {middle:?}, 95 of 100 within {late:?}");
    assert!(late < Duration::from_millis(5), "{late:?}");
}

/// The file is replaced as a whole, and one that is no use is not overwritten.
#[tokio::test]
async fn the_file() {
    let p = Place::new(&kept(5, 1)).await;
    let file = p.dir.join("outpost.json");
    let written = std::fs::read(&file).unwrap();
    let now = p.outpost.state.now();
    assert_eq!(
        serde_json::from_slice::<super::state::Kept>(&written).unwrap(),
        *now
    );
    assert!(!p.dir.join("outpost.json.part").exists());
    // Whoever reads it has no cookie.
    let written = String::from_utf8(written).unwrap();
    assert!(written.contains(&hash("cookie-of-wiki-0")) && !written.contains("cookie-of"));

    p.outpost.end(&hash("cookie-of-wiki-0")).await;
    assert_eq!(p.caddy("wiki.test", "/", "cookie-of-wiki-0").await.0, 302);
    for bad in ["", "{\"for", "[]", "{\"format\":2}"] {
        std::fs::write(&file, bad).unwrap();
        assert!(State::open(&file).is_err(), "{bad}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
    }
    assert!(State::open(&p.dir.join("none").join("outpost.json")).is_err());
}

/// It joins at the internal address, and speaks to nobody there who has not the
/// certificate of idp's own CA (FR-402, T46). What it guards goes on meanwhile.
#[tokio::test]
async fn a_false_idp_tells_an_outpost_nothing() {
    testdb::with(async |db| {
        let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "x".into()));
        let (cfg, line) = (cfg.unwrap(), Keys::new_line());
        let keys = || Keys::parse(&line).unwrap();
        db.check_key(&keys()).await.unwrap();
        let parts = Parts::new(&cfg, db.clone(), keys()).await.unwrap();
        let server = Server::new(db.clone(), keys(), parts.sites.clone());
        let (listener, addr) = server.listen("127.0.0.1:0").await.unwrap();
        let (me, inside) = (Origin::command(), format!("localhost:{}", addr.port()));
        let tenants = &parts.sites.tenants;
        let t = tenants.create(&me, "id.test", Some(&inside), "T").await;
        let t = t.unwrap().id;
        server.renew().await.unwrap();
        let app = parts.router(&cfg, None);
        let serving = tokio::spawn(async move {
            let forever = std::future::pending();
            server.serve(listener, app, forever).await
        });

        let (o, key) = parts.outposts.add(t, &me, "home").await.unwrap();
        let line = format!("{}&key={key}", parts.lines.line(t).await.unwrap());
        let p = Place::with(&json!({ "format": 1 }), Some(&line)).await;
        let listens = {
            let outpost = p.outpost.clone();
            tokio::spawn(async move { outpost.listen().await })
        };
        let until = async |is: &dyn Fn() -> bool| {
            for _ in 0..1200 {
                if is() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("waited a minute");
        };
        until(&|| p.outpost.is_ready()).await;
        let host = ("Wiki", "wiki.test");
        let guarded = parts
            .outposts
            .guard(t, &me, o.data().id, host, Guarding::default());
        guarded.await.unwrap();
        until(&|| p.outpost.host("wiki.test").is_some()).await;
        assert_eq!(p.caddy("wiki.test", "/", "").await.0, 302);
        listens.abort();

        // The same place under the same name, but the certificate is of another CA.
        let mut own = p.outpost.joined().unwrap();
        assert!(Guide::new(&own).unwrap().ask(None, 0).await.is_ok());
        let other = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        own.ca = Some(other.cert.pem());
        let said = Guide::new(&own).unwrap().ask(None, 0).await;
        let said = said.err().expect("it speaks to a false idp");
        assert!(said.contains("certificate"), "{said}");
        serving.abort();
    })
    .await;
}
