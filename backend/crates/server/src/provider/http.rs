//! The endpoints of OpenID Connect (contracts/http.md). What they decide is in
//! the core; here is only how the standards write it.

use std::sync::Arc;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use idp_core::kernel::Error;
use idp_core::provider::{
    Credentials, Failure, Farewell, Goodbye, Outcome, Params, Problem, Reason, SCOPES, STRENGTHS,
    Service, Site, Visitor, Waiting,
};
use serde_json::{Value, json};
use url::form_urlencoded::{self, Serializer};

use crate::inside::Inside;
use crate::sign::{self, Signer};

/// What the internal name of a tenant serves, and nothing else there.
pub const INTERNAL: &[&str] = &[DISCOVERY, KEYS, PUSH, TOKEN, USER_INFO, INTROSPECT, REVOKE];

const DISCOVERY: &str = "/.well-known/openid-configuration";
const AUTHORIZE: &str = "/oauth/authorize";
const LOGOUT: &str = "/oauth/logout";
const KEYS: &str = "/oauth/keys";
const PUSH: &str = "/oauth/par";
const TOKEN: &str = "/oauth/token";
const USER_INFO: &str = "/oauth/userinfo";
const INTROSPECT: &str = "/oauth/introspect";
const REVOKE: &str = "/oauth/revoke";

/// Bytes of a form at most.
const MAX_FORM: usize = 64 << 10;

#[derive(Clone)]
pub struct Handler {
    pub service: Arc<Service>,
    pub signer: Arc<Signer>,
    /// Since when idp counts anew: set up, restored or taken over.
    pub epoch: i64,
    /// What is only beside idp, by its names there: the endpoints that take
    /// passwords.
    pub beside: &'static [(&'static str, &'static str)],
    /// In development also at the public address.
    pub everywhere: bool,
}

/// The address of idp that was asked, e.g. `https://idp.internal:8861`. For
/// people and in tokens it is always that of the [`Site`].
#[derive(Clone)]
pub struct Asked(pub String);

/// The address a program calls from.
#[derive(Clone)]
pub struct Caller(pub String);

/// Where programs send people. Needs a [`Site`] and a [`Visitor`].
pub fn for_browsers(h: Handler) -> Router {
    Router::new()
        .route(AUTHORIZE, get(authorize).post(put_down))
        .route(LOGOUT, get(logout).post(logout_by_post))
        .with_state(h)
}

/// What programs ask for themselves. Needs a [`Site`], an [`Asked`] and a
/// [`Caller`].
pub fn for_programs(h: Handler) -> Router {
    Router::new()
        .route(DISCOVERY, get(discovery))
        .route("/.well-known/oauth-authorization-server", get(discovery))
        .route(KEYS, get(keys))
        .route(PUSH, post(push))
        .route(TOKEN, post(token))
        .route(USER_INFO, get(user_info).post(user_info))
        .route(INTROSPECT, post(introspect))
        .route(REVOKE, post(revoke))
        .with_state(h)
}

/// A program that asked at the internal address learns that it stays there with
/// everything that it asks for itself; only the browser goes to the public one.
async fn discovery(
    State(h): State<Handler>,
    inside: Option<Extension<Inside>>,
    Extension(site): Extension<Site>,
    Extension(Asked(asked)): Extension<Asked>,
) -> Response {
    let public = |path: &str| format!("{}{path}", site.issuer);
    let at = |path: &str| format!("{asked}{path}");
    let auth = [
        "client_secret_basic",
        "client_secret_post",
        "private_key_jwt",
        "none",
    ];
    let algorithms = ["ES256", "RS256"];
    let mut answer = json!({
        "issuer": site.issuer,
        "authorization_endpoint": public(AUTHORIZE),
        "pushed_authorization_request_endpoint": at(PUSH),
        "token_endpoint": at(TOKEN),
        "userinfo_endpoint": at(USER_INFO),
        "jwks_uri": at(KEYS),
        "introspection_endpoint": at(INTROSPECT),
        "revocation_endpoint": at(REVOKE),
        "end_session_endpoint": public(LOGOUT),
        "backchannel_logout_supported": true,
        "backchannel_logout_session_supported": true,
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "client_credentials"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": algorithms,
        "scopes_supported": SCOPES,
        "claims_supported": [
            "iss", "sub", "aud", "exp", "iat", "auth_time", "nonce", "acr", "amr", "sid",
            "email", "email_verified", "name",
        ],
        "acr_values_supported": STRENGTHS,
        "prompt_values_supported": ["none", "login", "select_account", "create"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": auth,
        "token_endpoint_auth_signing_alg_values_supported": algorithms,
        "introspection_endpoint_auth_methods_supported": auth,
        "introspection_endpoint_auth_signing_alg_values_supported": algorithms,
        "revocation_endpoint_auth_methods_supported": auth,
        "revocation_endpoint_auth_signing_alg_values_supported": algorithms,
        "authorization_response_iss_parameter_supported": true,
        "claims_parameter_supported": false,
        "request_parameter_supported": false,
        // Only those of pushed requests; idp fetches no address of a program.
        "request_uri_parameter_supported": false,
    });
    if h.everywhere || inside.is_some() {
        for (name, path) in h.beside {
            answer[name] = json!(at(path));
        }
    }
    cached(&answer)
}

async fn keys(State(h): State<Handler>, Extension(site): Extension<Site>) -> Response {
    match h.signer.published(site.tenant).await {
        Ok(keys) => cached(&keys),
        Err(e) => broken(&e),
    }
}

/// What is public and changes seldom.
pub fn cached(answer: &Value) -> Response {
    json(StatusCode::OK, "public, max-age=300", answer)
}

/// An answer for one program.
pub fn answer(status: StatusCode, answer: &Value) -> Response {
    json(status, "no-store", answer)
}

fn json(status: StatusCode, cache: &'static str, answer: &Value) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, cache),
    ];
    (status, headers, answer.to_string()).into_response()
}

/// Something is wrong with idp itself. Only the log says what.
pub fn broken(e: &Error) -> Response {
    tracing::error!(error = %e, "request failed");
    let text = "Something went wrong at our side. Please try again in a moment.";
    (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
}

pub fn read(query: &[u8]) -> Params {
    Params(form_urlencoded::parse(query).into_owned().collect())
}

pub fn write<'a>(params: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    Serializer::new(String::new()).extend_pairs(params).finish()
}

/// Sends the browser on. 303, so that it never sends a form again.
pub fn go(address: &str) -> Response {
    let Ok(address) = HeaderValue::from_str(address) else {
        return problem_page(Reason::Unreadable);
    };
    let headers = [
        (header::LOCATION, address),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    (StatusCode::SEE_OTHER, headers).into_response()
}

/// Sends the browser to an address of a program, with an answer.
fn go_back<'a>(address: &str, params: impl IntoIterator<Item = (&'a str, &'a str)>) -> Response {
    let params = write(params);
    let joint = match address {
        _ if params.is_empty() => "",
        a if a.ends_with(['?', '&']) => "",
        a if a.contains('?') => "&",
        _ => "?",
    };
    go(&format!("{address}{joint}{params}"))
}

/// The page gets a word that it knows, never a text: anybody can write its
/// address.
fn problem_page(reason: Reason) -> Response {
    go(match reason {
        Reason::UnknownProgram => "/problem?reason=unknown-program",
        Reason::RedirectAddress => "/problem?reason=redirect-address",
        Reason::RequestOver => "/problem?reason=request-over",
        Reason::Unreadable => "/problem?reason=unreadable",
    })
}

/// The address under which a browser asks again.
fn again(w: &Waiting) -> String {
    let params = write([
        ("client_id", w.client.as_str()),
        ("request_uri", w.reference.as_str()),
    ]);
    format!("{AUTHORIZE}?{params}")
}

/// To a page of idp, which knows where to go on afterwards.
fn page(path: &str, w: &Waiting) -> Response {
    go(&format!("{path}?{}", write([("next", again(w).as_str())])))
}

async fn authorize(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(who): Extension<Visitor>,
    req: Request,
) -> Response {
    let params = read(req.uri().query().unwrap_or_default().as_bytes());
    match h.service.authorize(&site, &who, params).await {
        Ok(Outcome::Back(address, answer)) => {
            go_back(&address, answer.iter().map(|(n, v)| (*n, v.as_str())))
        }
        Ok(Outcome::SignIn(w)) => page("/signin", &w),
        Ok(Outcome::SignUp(w)) => page("/join", &w),
        Ok(Outcome::NotAllowed(w)) => page("/denied", &w),
        Ok(Outcome::Agree(_, w)) => page("/move", &w),
        Ok(Outcome::Nowhere(reason)) => problem_page(reason),
        Err(e) => broken(&e),
    }
}

async fn put_down(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    req: Request,
) -> Response {
    let Some(params) = form(req).await else {
        return problem_page(Reason::Unreadable);
    };
    match h.service.put_down(&site, params).await {
        Ok(Some(w)) => go(&again(&w)),
        Ok(None) => problem_page(Reason::UnknownProgram),
        Err(e) => broken(&e),
    }
}

async fn logout(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(who): Extension<Visitor>,
    req: Request,
) -> Response {
    let params = read(req.uri().query().unwrap_or_default().as_bytes());
    leave(&h, &site, &who, &params, false).await
}

/// A POST of another site brings no cookies, so it would not find the session:
/// the browser asks again by GET. The one of our own page is the person's yes.
async fn logout_by_post(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(who): Extension<Visitor>,
    req: Request,
) -> Response {
    let ours = crate::is_same_origin(&req);
    let Some(params) = form(req).await else {
        return problem_page(Reason::Unreadable);
    };
    if ours && params.get("confirm") == Ok(Some("yes")) {
        return leave(&h, &site, &who, &params, true).await;
    }
    go_back(LOGOUT, logout_params(&params))
}

/// What a request to sign out consists of.
fn logout_params(params: &Params) -> impl Iterator<Item = (&str, &str)> {
    let known = [
        "id_token_hint",
        "client_id",
        "post_logout_redirect_uri",
        "state",
    ];
    let value = |name| params.get(name).ok().flatten().map(|v| (name, v));
    known.into_iter().filter_map(value)
}

async fn leave(
    h: &Handler,
    site: &Site,
    who: &Visitor,
    params: &Params,
    confirmed: bool,
) -> Response {
    match h.service.sign_out(site, who, params, confirmed).await {
        Ok(Goodbye::Ask) => go_back("/signout", logout_params(params)),
        Ok(Goodbye::Signed(Farewell::Back(address, state))) => {
            go_back(&address, state.as_deref().map(|s| ("state", s)))
        }
        Ok(Goodbye::Signed(Farewell::Here)) => go("/signout?done=yes"),
        Ok(Goodbye::Signed(Farewell::NotBack)) => go("/signout?done=yes&back=no"),
        Err(e) => broken(&e),
    }
}

/// The form of a request. None if it is something else.
async fn form(req: Request) -> Option<Params> {
    form_of(req, MAX_FORM).await
}

async fn form_of(req: Request, max: usize) -> Option<Params> {
    let kind = req.headers().get(header::CONTENT_TYPE)?.to_str().ok()?;
    let kind = kind.split(';').next()?.trim();
    if !kind.eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        return None;
    }
    let body = to_bytes(req.into_body(), max).await.ok()?;
    Some(read(&body))
}

/// The id and the secret in the Authorization header, both written as in a
/// form (RFC 6749, 2.3.1). An unreadable one names no program.
fn basic(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?;
    let read = || {
        let (scheme, value) = value.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let text = String::from_utf8(STANDARD.decode(value.trim()).ok()?).ok()?;
        let (id, secret) = text.split_once(':')?;
        let plain = |s: &str| {
            // One word of a form is a name without a value.
            let mut words = form_urlencoded::parse(s.as_bytes());
            words
                .next()
                .map_or(String::new(), |(name, _)| name.into_owned())
        };
        Some((plain(id), plain(secret)))
    };
    Some(read().unwrap_or_default())
}

/// A call of a program with a form.
pub struct Call {
    pub from: Credentials,
    pub params: Params,
}

pub async fn call(address: String, req: Request) -> Result<Call, Failure> {
    call_of(address, req, MAX_FORM).await
}

/// The same with so many bytes at most.
pub async fn call_of(address: String, req: Request, max: usize) -> Result<Call, Failure> {
    let from = Credentials {
        header: basic(req.headers()),
        address,
    };
    match form_of(req, max).await {
        Some(params) => Ok(Call { from, params }),
        None => Err(Failure::Problem(Problem {
            code: "invalid_request",
            text: "the body must be a form",
        })),
    }
}

pub fn refused(f: Failure) -> Response {
    let p = match f {
        Failure::Problem(p) => p,
        Failure::Fault(e) => {
            tracing::error!(error = %e, "request failed");
            let body = json!({ "error": "server_error" });
            return answer(StatusCode::INTERNAL_SERVER_ERROR, &body);
        }
    };
    let body = json!({ "error": p.code, "error_description": p.text });
    if p.code != "invalid_client" {
        let status = match p.code {
            "slow_down" => StatusCode::TOO_MANY_REQUESTS,
            _ => StatusCode::BAD_REQUEST,
        };
        return answer(status, &body);
    }
    let mut res = answer(StatusCode::UNAUTHORIZED, &body);
    let how = HeaderValue::from_static("Basic realm=\"idp\"");
    res.headers_mut().insert(header::WWW_AUTHENTICATE, how);
    res
}

async fn push(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let c = call(address, req).await?;
        h.service.pushed(&site, &c.from, c.params).await
    };
    match done.await {
        Ok((reference, length)) => answer(
            StatusCode::CREATED,
            &json!({ "request_uri": reference, "expires_in": length.whole_seconds() }),
        ),
        Err(f) => refused(f),
    }
}

async fn token(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let c = call(address, req).await?;
        if c.params.get("grant_type")? == Some("client_credentials") {
            let own = h.service.own_token(&site, &c.from, &c.params).await?;
            let (token, expires_in, scopes) = own;
            return Ok(json!({
                "access_token": token,
                "token_type": "Bearer",
                "expires_in": expires_in.whole_seconds(),
                "scope": scopes.join(" "),
            }));
        }
        let t = h.service.redeem(&site, &c.from, &c.params).await?;
        Ok(json!({
            "access_token": t.access_token,
            "token_type": "Bearer",
            "expires_in": t.expires_in.whole_seconds(),
            "id_token": t.id_token,
            "scope": t.scopes.join(" "),
        }))
    };
    let mut res = match done.await {
        Ok(tokens) => answer(StatusCode::OK, &tokens),
        Err(f) => refused(f),
    };
    // A program takes nothing from an older idp than it has seen (T23).
    res.headers_mut().insert("idp-epoch", h.epoch.into());
    res
}

/// The token in the Authorization header.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(token.trim())
}

/// `how`: what the header says is wrong.
pub fn no_token(how: &'static str) -> Response {
    let body = json!({ "error": "invalid_token" });
    let mut res = answer(StatusCode::UNAUTHORIZED, &body);
    let how = HeaderValue::from_static(how);
    res.headers_mut().insert(header::WWW_AUTHENTICATE, how);
    res
}

async fn introspect(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let c = call(address, req).await?;
        h.service.introspect(&site, &c.from, &c.params).await
    };
    match done.await {
        Ok(Some(claims)) => answer(StatusCode::OK, &sign::json(&claims)),
        Ok(None) => answer(StatusCode::OK, &json!({ "active": false })),
        Err(f) => refused(f),
    }
}

async fn revoke(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    req: Request,
) -> Response {
    let done = async {
        let c = call(address, req).await?;
        h.service.revoke(&site, &c.from, &c.params).await
    };
    match done.await {
        Ok(()) => answer(StatusCode::OK, &json!({})),
        Err(f) => refused(f),
    }
}

async fn user_info(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return no_token("Bearer");
    };
    match h.service.user_info(site.tenant, token).await {
        Ok(Some(claims)) => answer(StatusCode::OK, &sign::json(&claims)),
        Ok(None) => no_token("Bearer error=\"invalid_token\""),
        Err(e) => broken(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_keep_the_address() {
        for (address, expected) in [
            ("https://a.test/cb", "https://a.test/cb?code=a%26b"),
            ("https://a.test/cb?x=1", "https://a.test/cb?x=1&code=a%26b"),
            ("https://a.test/cb?", "https://a.test/cb?code=a%26b"),
        ] {
            let res = go_back(address, [("code", "a&b")]);
            assert_eq!(res.headers()[header::LOCATION], expected);
        }
    }

    #[test]
    fn programs_in_the_header() {
        let with = |value: &str| {
            let mut headers = HeaderMap::new();
            let value = HeaderValue::from_str(value).unwrap();
            headers.insert(header::AUTHORIZATION, value);
            basic(&headers).unwrap()
        };
        let own = |id: &str, secret: &str| (id.to_owned(), secret.to_owned());
        let coded = |text: &str| format!("Basic {}", STANDARD.encode(text));
        assert_eq!(with(&coded("wiki:s3cret")), own("wiki", "s3cret"));
        assert_eq!(with(&coded("a%3Ab:c%26d%2Be+f:g")), own("a:b", "c&d+e f:g"));
        assert_eq!(basic(&HeaderMap::new()), None);
        // There is one, but it names nobody. It must not count as missing.
        for bad in ["Basic", "Basic !", "Bearer x", &coded("no colon")] {
            assert_eq!(with(bad), own("", ""), "{bad}");
        }
    }
}
