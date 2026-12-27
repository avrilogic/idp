//! What browsers open below `/.idp/` on each host: the way to idp and back, and
//! out again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use idp_kit::{Kind, Trip, Wish, own_path};
use url::form_urlencoded;

use super::door::{COOKIE, cookies, named, one};
use super::guarded::{Guarded, Outpost, Refused, hash};
use super::guide::random;
use super::pages::{self, Next, page};

/// Says which browser has set out for idp.
const ON_THE_WAY: &str = "__Host-idp_trip";
/// So long somebody may take to sign in.
const LENGTH: Duration = Duration::from_secs(15 * 60);
/// On the way at the same time. If there are more, the oldest begins again.
const MOST: usize = 10_000;

/// Somebody who is at idp to sign in.
struct Way {
    browser: String,
    host: String,
    /// The page they wanted.
    to: String,
    since: Instant,
    trip: Trip,
}

#[derive(Clone)]
struct Handler {
    outpost: Arc<Outpost>,
    /// By the `state` of the trip. Only in memory: who is not signed in could
    /// make the file grow.
    ways: Arc<Mutex<HashMap<String, Way>>>,
}

impl Handler {
    fn set_out(&self, way: Way) {
        let mut ways = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
        ways.retain(|_, w| w.since.elapsed() < LENGTH);
        if ways.len() >= MOST {
            let oldest = ways.iter().min_by_key(|(_, w)| w.since);
            let oldest = oldest.map(|(state, _)| state.clone());
            ways.remove(&oldest.unwrap_or_default());
        }
        ways.insert(way.trip.state.clone(), way);
    }

    /// The way that ends here, if this browser has begun it at this host.
    fn back(&self, state: &str, host: &str, headers: &HeaderMap) -> Option<Way> {
        let mut ways = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
        let way = ways.get(state)?;
        let ours = cookies(headers, ON_THE_WAY).any(|c| hash(c) == way.browser);
        if way.host != host || !ours || way.since.elapsed() >= LENGTH {
            return None;
        }
        ways.remove(state)
    }
}

/// Needs `X-Forwarded-Proto` and `X-Forwarded-Host` from the proxy.
pub fn router(outpost: Arc<Outpost>) -> Router {
    let ways = Arc::default();
    Router::new()
        .route("/.idp/start", get(start))
        .route("/.idp/callback", get(callback))
        .route("/.idp/logout", get(leaving).post(leave))
        .route("/.idp/keys", get(keys))
        .with_state(Handler { outpost, ways })
}

/// The host that was asked, or what to say.
#[allow(clippy::result_large_err)]
fn at(o: &Outpost, headers: &HeaderMap) -> Result<Arc<Guarded>, Response> {
    let https = one(headers, "x-forwarded-proto") == Some("https");
    let name = one(headers, "x-forwarded-host");
    let name = name.map(|h| named(h, https)).unwrap_or_default();
    if !o.is_ready() {
        return Err(pages::away());
    }
    let Some(host) = o.host(&name) else {
        let text = "The proxy in front does not say which host this is, or this outpost does not guard it.";
        let title = "This is no address to sign in at";
        return Err(page(StatusCode::NOT_FOUND, title, text, &Next::Nothing));
    };
    if !https && host.origin.starts_with("https:") {
        // Else a browser would go round in circles: it keeps no cookie then.
        let text = "The proxy in front says that this request came without encryption.";
        let title = "This page needs https";
        return Err(page(StatusCode::BAD_REQUEST, title, text, &Next::Nothing));
    }
    Ok(host)
}

fn field(query: &str, name: &str) -> String {
    let mut all = form_urlencoded::parse(query.as_bytes());
    let found = all.find(|(n, _)| n == name);
    found.map(|(_, v)| v.into_owned()).unwrap_or_default()
}

fn go(to: &str, cookies: &[String]) -> Response {
    let Ok(to) = HeaderValue::from_str(to) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let headers = [
        (header::LOCATION, to),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    let mut res = (StatusCode::SEE_OTHER, headers).into_response();
    for cookie in cookies.iter().filter_map(|c| HeaderValue::from_str(c).ok()) {
        res.headers_mut().append(header::SET_COOKIE, cookie);
    }
    res
}

fn cookie(name: &str, value: &str, more: &str) -> String {
    format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax{more}")
}

/// The path that somebody wants, on this host and nowhere else (FR-407).
fn wanted(to: &str) -> &str {
    match own_path(to) {
        // Signing in leads to no page of ours.
        ours if ours.starts_with("/.idp/") => "/",
        path => path,
    }
}

fn refused(host: &Guarded, to: &str, r: &Refused) -> Response {
    tracing::warn!(host = host.told.host, "nobody was signed in: {}", r.reason);
    let to: String = form_urlencoded::byte_serialize(to.as_bytes()).collect();
    let again = format!("/.idp/start?to={to}");
    let (status, title, text) = match r.kind {
        Kind::Unavailable => return pages::away(),
        Kind::Cancelled => (
            StatusCode::OK,
            "You are not signed in",
            "You turned back at the sign-in.",
        ),
        _ => (
            StatusCode::BAD_REQUEST,
            "That did not work",
            "The sign-in was not confirmed, or it took too long. Begin again.",
        ),
    };
    page(status, title, text, &Next::Go("Sign in", &again))
}

async fn start(
    State(h): State<Handler>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let host = match at(&h.outpost, &headers) {
        Ok(host) => host,
        Err(res) => return res,
    };
    let to = field(&query.unwrap_or_default(), "to");
    let to = wanted(&to);
    if let Ok(Some(_)) = h.outpost.who(&host, cookies(&headers, COOKIE)).await {
        return go(to, &[]);
    }
    let Some(provider) = host.provider() else {
        return pages::away();
    };
    let (address, trip) = match provider.begin(Wish::SignIn).await {
        Ok(begun) => begun,
        Err(r) => return refused(&host, to, &r.into()),
    };
    // Another tab may be on its way already: the same cookie counts for both.
    let there = cookies(&headers, ON_THE_WAY).find(|c| c.len() == 43);
    let browser = there.map_or_else(random, str::to_owned);
    h.set_out(Way {
        browser: hash(&browser),
        host: host.told.host.clone(),
        to: to.to_owned(),
        since: Instant::now(),
        trip,
    });
    let more = format!("; Max-Age={}", LENGTH.as_secs());
    go(&address, &[cookie(ON_THE_WAY, &browser, &more)])
}

async fn callback(
    State(h): State<Handler>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let host = match at(&h.outpost, &headers) {
        Ok(host) => host,
        Err(res) => return res,
    };
    let (query, name) = (query.unwrap_or_default(), host.told.host.as_str());
    let Some(way) = h.back(&field(&query, "state"), name, &headers) else {
        let refusal = Refused {
            kind: Kind::Invalid,
            reason: "this browser has not set out for idp, or too long ago".into(),
        };
        return refused(&host, "/", &refusal);
    };
    match h.outpost.sign_in(name, &way.trip, &query).await {
        Ok(Some(new)) => {
            // The one before is over: nobody could end it any more.
            for before in cookies(&headers, COOKIE) {
                h.outpost.end(&hash(before)).await;
            }
            go(&way.to, &[cookie(COOKIE, &new, "")])
        }
        Ok(None) => page(
            StatusCode::FORBIDDEN,
            "You may not use this app",
            "You are signed in, but this app is not open to you. An administrator of the identity service can change that.",
            &Next::Nothing,
        ),
        Err(r) => refused(&host, &way.to, &r),
    }
}

async fn leaving(State(h): State<Handler>, headers: HeaderMap) -> Response {
    match at(&h.outpost, &headers) {
        Ok(host) => page(
            StatusCode::OK,
            "Sign out?",
            &format!("You will be signed out of {}.", host.told.name),
            &Next::Do("Sign out"),
        ),
        Err(res) => res,
    }
}

async fn leave(State(h): State<Handler>, headers: HeaderMap) -> Response {
    let host = match at(&h.outpost, &headers) {
        Ok(host) => host,
        Err(res) => return res,
    };
    let from = headers.get("sec-fetch-site");
    if from.is_some_and(|site| site != "same-origin" && site != "none") {
        return (StatusCode::FORBIDDEN, "another site asked for this").into_response();
    }
    for cookie in cookies(&headers, COOKIE) {
        h.outpost.end(&hash(cookie)).await;
    }
    let gone = cookie(COOKIE, "", "; Max-Age=0");
    let Some(provider) = host.provider() else {
        return go("/", &[gone]);
    };
    // idp asks whether they want to sign out there, too.
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &host.told.program)
        .append_pair("post_logout_redirect_uri", &format!("{}/", host.origin))
        .finish();
    go(
        &format!("{}/oauth/logout?{query}", provider.issuer()),
        &[gone],
    )
}

/// The keys of the assertion, for the app.
async fn keys(State(h): State<Handler>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "public, max-age=300"),
    ];
    (headers, h.outpost.signer.published.to_string()).into_response()
}
