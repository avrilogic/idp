//! What reverse proxies ask before they let a request through
//! (specs/005-outposts/contracts/http.md). nginx has an address of its own: each
//! reads the headers that its proxy sets, and no others, so that nobody can
//! smuggle in those of the other one.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use url::form_urlencoded::byte_serialize;

use super::guarded::{Guarded, Outpost, Says};
use super::guide::clock;
use super::pages::{self, Next, page};
use super::state::{Names, Visitor};

/// The cookie of a session, one for each host. Browsers take a name that begins
/// like this from the host itself only.
pub const COOKIE: &str = "__Host-idp_outpost";

/// What a proxy wants to know about a request.
#[derive(Debug, PartialEq, Eq)]
pub struct Question<'a> {
    pub https: bool,
    /// Without the port that belongs to the scheme.
    pub host: String,
    /// Path and query, letter by letter as they came.
    pub address: &'a str,
    /// Somebody looks at the answer, and can sign in.
    pub page: bool,
}

/// The header, if it is there once: of two nobody knows whose they are.
pub fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut all = headers.get_all(name).iter();
    let first = all.next().filter(|_| all.next().is_none())?;
    first.to_str().ok().filter(|v| !v.is_empty())
}

fn is_https(scheme: &str) -> Option<bool> {
    match scheme {
        // Traefik writes ws for a WebSocket.
        "https" | "wss" => Some(true),
        "http" | "ws" => Some(false),
        _ => None,
    }
}

/// As the outpost knows it.
pub fn named(host: &str, https: bool) -> String {
    let host = host.to_ascii_lowercase();
    let usual = if https { ":443" } else { ":80" };
    host.strip_suffix(usual).unwrap_or(&host).to_owned()
}

fn is_page(headers: &HeaderMap, method: &str) -> bool {
    if !matches!(method, "GET" | "HEAD") {
        return false;
    }
    match headers.get("sec-fetch-mode") {
        Some(mode) => mode == "navigate",
        None => {
            let accepts = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok());
            accepts.is_some_and(|a| a.contains("text/html"))
        }
    }
}

/// `X-Original-URL` holds the whole address. It is not parsed like one: that
/// would clean the path, and what is free is said about the one that came.
fn of_nginx(headers: &HeaderMap) -> Option<Question<'_>> {
    let (scheme, rest) = one(headers, "x-original-url")?.split_once("://")?;
    let (host, address) = rest.split_at(rest.find('/')?);
    let https = is_https(scheme)?;
    Some(Question {
        https,
        host: named(host, https),
        address,
        page: is_page(headers, one(headers, "x-original-method")?),
    })
}

/// Caddy and Traefik send the same.
fn of_others(headers: &HeaderMap) -> Option<Question<'_>> {
    let https = is_https(one(headers, "x-forwarded-proto")?)?;
    let address = one(headers, "x-forwarded-uri")?;
    Some(Question {
        https,
        host: named(one(headers, "x-forwarded-host")?, https),
        address: address.starts_with('/').then_some(address)?,
        page: is_page(headers, one(headers, "x-forwarded-method")?),
    })
}

/// The values of a cookie.
pub fn cookies<'a>(headers: &'a HeaderMap, name: &'a str) -> impl Iterator<Item = &'a str> {
    let all = headers.get_all(header::COOKIE).iter();
    let all = all.filter_map(|v| v.to_str().ok());
    let all = all.flat_map(|v| v.split(';'));
    let all = all.filter_map(|pair| pair.trim().split_once('='));
    all.filter_map(move |(n, value)| (n == name).then_some(value))
}

pub fn router(outpost: Arc<Outpost>) -> Router {
    Router::new()
        .route("/auth/nginx", any(nginx))
        .route("/auth/forward", any(forward))
        .with_state(outpost)
}

/// nginx shows nobody what stands in the answer.
async fn nginx(State(o): State<Arc<Outpost>>, headers: HeaderMap) -> Response {
    match decide(&o, of_nginx(&headers), &headers).await {
        Decided::Yes(for_app) => (StatusCode::OK, for_app).into_response(),
        Decided::SignIn(at) => {
            let at = HeaderValue::from_str(&at.unwrap_or_default());
            let at = at.unwrap_or(HeaderValue::from_static(""));
            let headers = [(HeaderName::from_static("x-idp-location"), at)];
            (StatusCode::UNAUTHORIZED, headers).into_response()
        }
        Decided::Strange | Decided::Forged => StatusCode::BAD_REQUEST.into_response(),
        Decided::NotOurs => StatusCode::FORBIDDEN.into_response(),
        Decided::Away => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Caddy and Traefik pass on every answer but a yes as it is.
async fn forward(State(o): State<Arc<Outpost>>, headers: HeaderMap) -> Response {
    match decide(&o, of_others(&headers), &headers).await {
        Decided::Yes(for_app) => (StatusCode::OK, for_app).into_response(),
        Decided::SignIn(Some(at)) => (StatusCode::FOUND, [(header::LOCATION, at)]).into_response(),
        Decided::SignIn(None) => (StatusCode::UNAUTHORIZED, "not signed in").into_response(),
        Decided::Strange => {
            let text = "the proxy does not say what was asked for (docu/outposts.md)";
            (StatusCode::BAD_REQUEST, text).into_response()
        }
        Decided::Forged => {
            let text = "a header of this request could be taken for one that says who is signed in";
            (StatusCode::BAD_REQUEST, text).into_response()
        }
        Decided::NotOurs => page(
            StatusCode::FORBIDDEN,
            "Nobody may in here",
            "The proxy asks about a host that this outpost does not guard.",
            &Next::Nothing,
        ),
        Decided::Away => pages::away(),
    }
}

/// The names under which an app hears who is there, as HTTP compares them.
const NAMES: [&str; 6] = [
    "x-idp-id",
    "x-idp-user",
    "x-idp-name",
    "x-idp-email",
    "x-idp-groups",
    "x-idp-assertion",
];

/// Whether an app could take a header of the client for one of ours, though the
/// proxy does not: behind CGI, WSGI or PHP `X-Idp_User` and `X.Idp.User` are
/// read like `X-Idp-User`. One that is written like ours the proxy replaces.
fn looks_like_ours(headers: &HeaderMap, own: &Names) -> bool {
    let own = [&own.user, &own.name, &own.email, &own.groups];
    let ours = |name: &str| {
        NAMES.contains(&name) || own.into_iter().any(|own| own.eq_ignore_ascii_case(name))
    };
    headers.keys().any(|name| {
        let name = name.as_str();
        let plain = name.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        plain != name && ours(&plain)
    })
}

enum Decided {
    Yes(HeaderMap),
    /// Where to sign in, if it was a page.
    SignIn(Option<String>),
    Strange,
    /// The client says itself who it is, in a way that some proxies let through.
    Forged,
    NotOurs,
    Away,
}

async fn decide(o: &Outpost, question: Option<Question<'_>>, headers: &HeaderMap) -> Decided {
    let Some(q) = question else {
        tracing::warn!("a proxy asks without the headers that say what for");
        return Decided::Strange;
    };
    if !o.is_ready() {
        return Decided::Away;
    }
    let Some(host) = o.host(&q.host) else {
        return Decided::NotOurs;
    };
    // Also where nobody has to be signed in (T22).
    if looks_like_ours(headers, &host.told.headers) {
        return Decided::Forged;
    }
    // Whoever comes without encryption has to come again.
    let safe = q.https || host.origin.starts_with("http://");
    let cookies = cookies(headers, COOKIE).filter(|_| safe);
    match o.asks(&host, q.address, cookies).await {
        Says::Away => Decided::Away,
        Says::SignIn if !q.page => Decided::SignIn(None),
        Says::SignIn => {
            let to: String = byte_serialize(q.address.as_bytes()).collect();
            Decided::SignIn(Some(format!("{}/.idp/start?to={to}", host.origin)))
        }
        Says::Yes(who) => match for_app(o, &host, who) {
            Ok(headers) => Decided::Yes(headers),
            Err(e) => {
                tracing::error!("no headers for {}: {e}", host.told.host);
                Decided::Away
            }
        },
    }
}

/// What the app hears of who is there. Every name is in every answer, empty if
/// there is nothing: a proxy that copies only what is there would leave what the
/// client has sent (T22).
fn for_app(
    o: &Outpost,
    host: &Guarded,
    who: Option<(String, Visitor)>,
) -> idp_core::kernel::Result<HeaderMap> {
    let assertion = match &who {
        Some((sub, who)) => o.signer.sign(&host.origin, sub, who, clock())?,
        None => String::new(),
    };
    let (sub, who) = who.unwrap_or_default();
    // Between groups stands a comma, so none can stand in one.
    let groups: Vec<String> = who.groups.iter().map(|g| g.replace(',', " ")).collect();
    let groups = groups.join(",");
    let (own, mut headers) = (&host.told.headers, HeaderMap::new());
    let values = [&sub, &who.user, &who.name, &who.email, &groups, &assertion];
    for (name, value) in NAMES.into_iter().zip(values).chain([
        (own.user.as_str(), &who.user),
        (&own.name, &who.name),
        (&own.email, &who.email),
        (&own.groups, &groups),
    ]) {
        if !name.is_empty() {
            let value: String = value.chars().filter(|c| !c.is_control()).collect();
            let name = HeaderName::from_bytes(name.as_bytes())?;
            headers.insert(name, HeaderValue::from_bytes(value.as_bytes())?);
        }
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(headers)
}
