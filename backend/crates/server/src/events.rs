//! What programs hear of, over Shared Signals with poll delivery
//! (specs/002-confirmed-sign-in/contracts/http.md): events until they have
//! taken them, and a comparison after a gap. A program calls with a token of its
//! own; whoever has nothing to hear waits until there is something.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use idp_core::kernel::{Error, Kind, TenantId, Uuid};
use idp_core::provider::{self, Site};
use idp_core::stream::{Batch, Event, Known, MOST, Picture, Service, Shown, State as Is, What};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::bell::{Bell, Place, Waiting};
use crate::provider::http::{Asked, answer, bearer, broken, no_token};
use crate::rights::only_inside;
use crate::sign::Signer;

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[ABOUT, KEYS, STREAM, STATUS, VERIFY, POLL, COMPARE];

const ABOUT: &str = "/.well-known/ssf-configuration";
const KEYS: &str = "/events/keys";
const STREAM: &str = "/events/stream";
const STATUS: &str = "/events/status";
const VERIFY: &str = "/events/verify";
const POLL: &str = "/events/poll";
const COMPARE: &str = "/events/compare";

/// So long a program waits for something new.
const WAIT: Duration = Duration::from_secs(25);
/// Bytes of a question at most, and of a comparison: 50,000 sessions.
const MAX_ASKED: usize = 256 << 10;
const MAX_KNOWN: usize = 4 << 20;

const POLLED: &str = "urn:ietf:rfc:8936";
const CAEP: &str = "https://schemas.openid.net/secevent/caep/event-type/";
const RISC: &str = "https://schemas.openid.net/secevent/risc/event-type/";
const SSF: &str = "https://schemas.openid.net/secevent/ssf/event-type/";
const KINDS: [(&str, &str); 6] = [
    (CAEP, "session-established"),
    (CAEP, "session-revoked"),
    (CAEP, "token-claims-change"),
    (RISC, "account-disabled"),
    (RISC, "account-enabled"),
    (RISC, "account-purged"),
];

#[derive(Clone)]
pub struct Handler {
    pub provider: Arc<provider::Service>,
    pub streams: Arc<Service>,
    pub signer: Arc<Signer>,
    pub bell: Bell,
    pub waiting: Waiting,
    /// In development also at the public address.
    pub everywhere: bool,
}

/// Needs a [`Site`] and an [`Asked`].
pub fn router(h: Handler) -> Router {
    Router::new()
        .route(ABOUT, get(about))
        .route(KEYS, get(keys))
        .route(STREAM, get(stream).post(open).delete(close))
        .route(STATUS, get(status))
        .route(VERIFY, post(verify))
        .route(POLL, post(poll))
        .route(COMPARE, post(compare))
        .layer(axum::middleware::from_fn_with_state(
            h.everywhere,
            only_inside,
        ))
        .with_state(h)
}

async fn about(
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
) -> Response {
    let at = |path: &str| format!("{asked}{path}");
    let about = json!({
        "spec_version": "1_0",
        "issuer": site.issuer,
        "jwks_uri": at(KEYS),
        "delivery_methods_supported": [POLLED],
        "configuration_endpoint": at(STREAM),
        "status_endpoint": at(STATUS),
        "verification_endpoint": at(VERIFY),
        "poll_endpoint": at(POLL),
        "comparison_endpoint": at(COMPARE),
        "authorization_schemes": [{ "spec_urn": "urn:ietf:rfc:6749" }],
        "default_subjects": "ALL",
    });
    answer(StatusCode::OK, &about)
}

async fn keys(State(h): State<Handler>, Extension(site): Extension<Site>) -> Response {
    match h.signer.published_events(site.tenant).await {
        Ok(keys) => answer(StatusCode::OK, &keys),
        Err(e) => broken(&e),
    }
}

fn no(status: StatusCode, error: &str) -> Response {
    answer(status, &json!({ "error": error }))
}

/// What a refusal of the core is in HTTP.
fn refused(e: Error) -> Response {
    match e.kind() {
        Some(Kind::NotFound) => no(StatusCode::NOT_FOUND, "no_stream"),
        Some(Kind::Exists) => no(StatusCode::CONFLICT, "stream_exists"),
        _ => broken(&e),
    }
}

/// Which program calls, if its token is good for `scope`.
async fn caller(
    h: &Handler,
    t: TenantId,
    headers: &HeaderMap,
    scope: &str,
) -> Result<String, Response> {
    let token = bearer(headers).ok_or_else(|| no_token("Bearer"))?;
    let found = h.provider.holder(t, token).await.map_err(|e| broken(&e))?;
    let own = found.ok_or_else(|| no_token("Bearer error=\"invalid_token\""))?;
    if own.scopes.iter().any(|s| s == scope) {
        Ok(own.client)
    } else {
        Err(no(StatusCode::FORBIDDEN, "insufficient_scope"))
    }
}

async fn read<T: DeserializeOwned>(req: Request, max: usize) -> Result<T, Response> {
    let bad = |_| no(StatusCode::BAD_REQUEST, "invalid_request");
    let body = to_bytes(req.into_body(), max)
        .await
        .map_err(|_| no(StatusCode::PAYLOAD_TOO_LARGE, "too_large"))?;
    serde_json::from_slice(&body).map_err(bad)
}

/// A question (RFC 8936, 2.4).
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Question {
    max_events: Option<usize>,
    return_immediately: bool,
    ack: Vec<String>,
    set_errs: BTreeMap<String, Trouble>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Trouble {
    err: String,
    description: String,
}

/// The number of an event in its id.
fn number(jti: &str) -> Option<i64> {
    jti.rsplit_once('.')?.1.parse().ok()
}

/// What comes from outside, for the log: one line, and short.
fn clean(text: &str) -> String {
    let kept = text.chars().filter(|c| !c.is_control()).take(200);
    kept.collect()
}

async fn poll(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.read").await?;
        let q: Question = read(req, MAX_ASKED).await?;
        for (jti, t) in &q.set_errs {
            let (event, error, text) = (clean(jti), clean(&t.err), clean(&t.description));
            tracing::warn!(
                program,
                event,
                error,
                text,
                "a program could not read an event"
            );
        }
        let done = q.ack.iter().chain(q.set_errs.keys());
        let done: Vec<i64> = done.filter_map(|jti| number(jti)).collect();
        let most = q.max_events.unwrap_or(100).min(MOST);
        let until = Instant::now() + WAIT;
        let waits = !q.return_immediately && most > 0;
        let _place = match Place::take(&h.waiting, (site.tenant, program.clone())) {
            None if waits => return Err(no(StatusCode::TOO_MANY_REQUESTS, "too_many")),
            place => place,
        };
        next(&h, &site, &program, (&done, most), waits.then_some(until)).await
    };
    done.await.unwrap_or_else(|res: Response| res)
}

async fn next(
    h: &Handler,
    site: &Site,
    program: &str,
    (mut done, most): (&[i64], usize),
    until: Option<Instant>,
) -> Result<Response, Response> {
    // Before the first look, so that nothing falls in between.
    let mut ear = h.bell.ear();
    loop {
        let batch = h.streams.take(site.tenant, program, done, most).await;
        let batch = batch.map_err(|e| broken(&e))?;
        let batch = batch.ok_or_else(|| no(StatusCode::NOT_FOUND, "no_stream"))?;
        done = &[];
        if let (true, Some(until)) = (batch.events.is_empty(), until)
            && ear.hears(site.tenant, until).await
        {
            continue;
        }
        return written(h, site, program, &batch)
            .await
            .map_err(|e| broken(&e));
    }
}

async fn written(
    h: &Handler,
    site: &Site,
    program: &str,
    batch: &Batch,
) -> Result<Response, Error> {
    let mut sets = Map::new();
    for e in &batch.events {
        let claims = claims(site, program, batch.stream, e);
        let set = h.signer.event(site.tenant, &claims).await?;
        sets.insert(id(batch.stream, e.number), json!(set));
    }
    let body = json!({ "sets": sets, "moreAvailable": batch.more });
    let mut res = answer(StatusCode::OK, &body);
    let at = HeaderValue::from_str(&format!("{}.{}", batch.epoch, batch.last))?;
    res.headers_mut().insert("idp-events", at);
    Ok(res)
}

fn id(stream: Uuid, number: i64) -> String {
    format!("{stream}.{number}")
}

/// What an account shows, in the words of ID tokens.
fn shown(s: &Shown) -> Value {
    let mut all = Map::new();
    for (name, value) in [
        ("name", &s.name),
        ("preferred_username", &s.username),
        ("locale", &s.language),
    ] {
        all.extend(value.as_ref().map(|v| (name.to_owned(), json!(v))));
    }
    if let Some(email) = &s.email {
        all.insert("email".to_owned(), json!(email));
        all.insert("email_verified".to_owned(), json!(true));
    }
    Value::Object(all)
}

/// An event as RFC 8417 writes it.
fn claims(site: &Site, program: &str, stream: Uuid, e: &Event) -> Value {
    let at = e.at.unix_timestamp();
    let user = json!({
        "format": "iss_sub", "iss": site.issuer, "sub": e.account.map(|a| a.to_string()),
    });
    let session = |sid: &Uuid| {
        json!({
            "format": "complex", "user": user,
            "session": { "format": "opaque", "id": sid },
        })
    };
    let (kind, subject, mut content) = match &e.what {
        What::Established { sid, acr, amr, .. } => {
            (KINDS[0], session(sid), json!({ "acr": acr, "amr": amr }))
        }
        What::Ended { sid } => (KINDS[1], session(sid), json!({})),
        What::Changed(claims) => (KINDS[2], user, json!({ "claims": shown(claims) })),
        What::Closed => (KINDS[3], user, json!({})),
        What::Opened => (KINDS[4], user, json!({})),
        What::Gone => (KINDS[5], user, json!({})),
        What::Check(state) => (
            (SSF, "verification"),
            json!({ "format": "opaque", "id": stream }),
            state.as_ref().map_or(json!({}), |s| json!({ "state": s })),
        ),
    };
    if !matches!(e.what, What::Check(_)) {
        content["event_timestamp"] = json!(at);
    }
    let mut all = json!({
        "iss": site.issuer,
        "aud": program,
        "iat": at,
        "jti": id(stream, e.number),
        "idp_number": e.number,
        "sub_id": subject,
        "events": { format!("{}{}", kind.0, kind.1): content },
    });
    if let What::Established { txn: Some(txn), .. } = &e.what {
        all["txn"] = json!(txn);
    }
    all
}

/// What a program has. A name that is no id is one that idp cannot know.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Has {
    sessions: Vec<String>,
    accounts: Vec<String>,
    all_accounts: bool,
    administrators: Option<Vec<String>>,
    kept_here: Option<u32>,
}

async fn compare(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.manage").await?;
        let has: Has = read(req, MAX_KNOWN).await?;
        let ids = |all: &[String]| all.iter().filter_map(|s| s.parse().ok()).collect();
        let known = Known {
            sessions: ids(&has.sessions),
            accounts: ids(&has.accounts),
            all_accounts: has.all_accounts,
            administrators: has.administrators.as_deref().map(ids),
            kept_there: has.kept_here.map(i64::from),
        };
        let picture = h.streams.compare(site.tenant, &program, &known).await;
        Ok(drawn(&picture.map_err(|e| broken(&e))?, &has.accounts))
    };
    done.await.unwrap_or_else(|res: Response| res)
}

fn drawn(p: &Picture, asked: &[String]) -> Response {
    let sessions = p.sessions.iter().map(|s| {
        let mut one = json!({
            "sid": s.sid, "sub": s.account, "acr": s.acr, "amr": s.amr, "live": s.live,
        });
        if let Some(txn) = &s.txn {
            one["txn"] = json!(txn);
        }
        one
    });
    let accounts = p.accounts.iter().map(|(id, state, claims)| {
        let state = match state {
            Is::Open => "open",
            Is::Closed => "closed",
            Is::Gone => "gone",
            Is::Unknown => "unknown",
        };
        let mut one = json!({ "sub": id, "state": state });
        if let Some(claims) = claims {
            one["claims"] = shown(claims);
        }
        one
    });
    let odd = asked.iter().filter(|s| s.parse::<Uuid>().is_err());
    let odd = odd.map(|s| json!({ "sub": s, "state": "unknown" }));
    let body = json!({
        "stream": p.stream,
        "epoch": p.epoch,
        "number": p.number,
        "sessions": sessions.collect::<Vec<_>>(),
        "accounts": accounts.chain(odd).collect::<Vec<_>>(),
    });
    answer(StatusCode::OK, &body)
}

/// Which stream a receiver means that is not ours.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Which {
    stream_id: Option<String>,
    state: Option<String>,
}

fn configuration(site: &Site, asked: &str, program: &str, id: Uuid) -> Value {
    let kinds: Vec<String> = KINDS.iter().map(|(a, b)| format!("{a}{b}")).collect();
    json!({
        "stream_id": id,
        "iss": site.issuer,
        "aud": program,
        "delivery": { "method": POLLED, "endpoint_url": format!("{asked}{POLL}") },
        "events_supported": kinds,
        "events_requested": kinds,
        "events_delivered": kinds,
        "min_verification_interval": 60,
    })
}

async fn stream(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.read").await?;
        let id = which.stream_id.as_deref();
        let one = match h.streams.stream(site.tenant, &program, id).await {
            Ok(s) => Some(configuration(&site, &asked, &program, s.id)),
            Err(e) if id.is_none() && e.kind() == Some(Kind::NotFound) => None,
            Err(e) => return Err(refused(e)),
        };
        Ok(match (id, one) {
            (Some(_), Some(one)) => answer(StatusCode::OK, &one),
            (_, one) => answer(StatusCode::OK, &Value::Array(one.into_iter().collect())),
        })
    };
    done.await.unwrap_or_else(|res: Response| res)
}

async fn open(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
    headers: HeaderMap,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.manage").await?;
        let new = h.streams.open(site.tenant, &program).await;
        let new = new.map_err(refused)?;
        let body = configuration(&site, &asked, &program, new.id);
        Ok(answer(StatusCode::CREATED, &body))
    };
    done.await.unwrap_or_else(|res: Response| res)
}

async fn close(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.manage").await?;
        let closed = h
            .streams
            .close(site.tenant, &program, which.stream_id.as_deref());
        closed.await.map_err(refused)?;
        Ok(StatusCode::NO_CONTENT.into_response())
    };
    done.await.unwrap_or_else(|res: Response| res)
}

async fn status(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.read").await?;
        let found = h
            .streams
            .stream(site.tenant, &program, which.stream_id.as_deref());
        let found = found.await.map_err(refused)?;
        let body = json!({ "stream_id": found.id, "status": "enabled" });
        Ok(answer(StatusCode::OK, &body))
    };
    done.await.unwrap_or_else(|res: Response| res)
}

async fn verify(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let done = async {
        let program = caller(&h, site.tenant, &headers, "ssf.manage").await?;
        let which: Which = read(req, MAX_ASKED).await?;
        let state = which.state.as_deref();
        if state.is_some_and(|s| s.len() > 1000) {
            return Err(no(StatusCode::BAD_REQUEST, "invalid_request"));
        }
        let id = which.stream_id.as_deref();
        let done = h.streams.check(site.tenant, &program, id, state).await;
        Ok(match done.map_err(refused)? {
            true => StatusCode::NO_CONTENT.into_response(),
            false => {
                let mut res = no(StatusCode::TOO_MANY_REQUESTS, "too_many");
                let after = HeaderValue::from_static("60");
                res.headers_mut().insert(header::RETRY_AFTER, after);
                res
            }
        })
    };
    done.await.unwrap_or_else(|res: Response| res)
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::Time;

    use super::*;

    #[test]
    fn events_as_the_standard_writes_them() {
        let site = Site {
            tenant: TenantId(Uuid::nil()),
            issuer: "https://id.test".into(),
            may_ask: false,
        };
        let (ada, sid) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let stream = Uuid::from_u128(3);
        let of = |what| {
            let e = Event {
                number: 118,
                at: Time::UNIX_EPOCH,
                account: Some(ada),
                what,
            };
            claims(&site, "wiki", stream, &e)
        };
        let begun = of(What::Established {
            sid,
            txn: Some("n".into()),
            acr: "phr".into(),
            amr: vec!["swk".into()],
        });
        let user = json!({ "format": "iss_sub", "iss": "https://id.test", "sub": ada });
        assert_eq!(
            begun,
            json!({
                "iss": "https://id.test", "aud": "wiki", "iat": 0, "txn": "n",
                "jti": format!("{stream}.118"), "idp_number": 118,
                "sub_id": { "format": "complex", "user": user,
                            "session": { "format": "opaque", "id": sid } },
                "events": { "https://schemas.openid.net/secevent/caep/event-type/session-established":
                            { "event_timestamp": 0, "acr": "phr", "amr": ["swk"] } },
            })
        );
        assert_eq!(number(begun["jti"].as_str().unwrap()), Some(118));
        let renamed = of(What::Changed(Shown {
            name: Some("Ada".into()),
            username: None,
            language: Some("de".into()),
            email: Some("ada@id.test".into()),
        }));
        assert_eq!(renamed["sub_id"], user);
        let content = &renamed["events"][format!("{CAEP}token-claims-change")];
        let expected = json!({ "name": "Ada", "locale": "de", "email": "ada@id.test", "email_verified": true });
        assert_eq!(content["claims"], expected);
        // Nobody could tell it from an ID token but for these.
        assert!(begun.get("exp").is_none() && begun.get("sub").is_none());
    }
}
