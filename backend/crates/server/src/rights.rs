//! What programs send and fetch about rights, in JSON
//! (specs/004-permissions/contracts/http.md): their manifest, and what people
//! may do in them. A program proves itself as at the token endpoint. Whoever
//! asks again waits until something is new, so that a role that is taken away
//! is gone within a second or two.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Router};
use idp_core::agent;
use idp_core::kernel::{Kind, Uuid};
use idp_core::permission::{At, FIRST_FORMAT, Fetched, Mode, Received, Service, Told};
use idp_core::provider::{self, Failure, Params, Problem, Site};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::bell::{Bell, Place, Waiting};
use crate::inside::Inside;
use crate::permission::json;
use crate::provider::http::{Caller, answer, call_of, refused};

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[MANIFEST, BUNDLE];

const MANIFEST: &str = "/permissions/manifest";
const BUNDLE: &str = "/permissions/bundle";

/// Bytes of a manifest at most.
const MAX_MANIFEST: usize = 256 << 10;
/// A form writes one byte in up to three; and there is what else it says.
const MAX_FORM: usize = 3 * MAX_MANIFEST + (16 << 10);
/// So long a program may wait for something new.
const MAX_WAIT: u64 = 25;
/// So many keys are noted as used with one question.
const MAX_USED: usize = 1000;

#[derive(Clone)]
pub struct Handler {
    pub provider: Arc<provider::Service>,
    pub rights: Arc<Service>,
    pub agents: Arc<agent::Service>,
    pub bell: Bell,
    pub waiting: Waiting,
    /// In development also at the public address.
    pub everywhere: bool,
}

/// Needs a [`Site`] and a [`Caller`].
pub fn router(h: Handler) -> Router {
    Router::new()
        .route(MANIFEST, post(manifest))
        .route(BUNDLE, post(bundle))
        .with_state(h)
}

/// Who may do what is for programs beside idp only, never for the internet.
pub fn not_here(everywhere: bool, inside: Option<&Extension<Inside>>) -> Option<Response> {
    let here = everywhere || inside.is_some();
    (!here).then(|| (StatusCode::NOT_FOUND, "not found").into_response())
}

/// The same for all of a router.
pub async fn only_inside(
    State(everywhere): State<bool>,
    inside: Option<Extension<Inside>>,
    req: Request,
    next: Next,
) -> Response {
    match not_here(everywhere, inside.as_ref()) {
        Some(res) => res,
        None => next.run(req).await,
    }
}

fn wrong(text: &'static str) -> Failure {
    let code = "invalid_request";
    Failure::Problem(Problem { code, text })
}

/// Takes the only field of a name out of a form.
fn taken(params: &mut Params, name: &str) -> Option<String> {
    let at = params.0.iter().position(|(n, _)| n == name)?;
    let (_, value) = params.0.swap_remove(at);
    (!params.0.iter().any(|(n, _)| n == name)).then_some(value)
}

fn mistakes(all: impl IntoIterator<Item = (String, String)>) -> Response {
    let all = all.into_iter();
    let all: Vec<Value> = all
        .map(|(at, says)| json!({ "at": at, "says": says }))
        .collect();
    answer(StatusCode::UNPROCESSABLE_ENTITY, &json!({ "errors": all }))
}

async fn manifest(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(h.everywhere, inside.as_ref()) {
        return res;
    }
    let done = async {
        let mut c = call_of(address.clone(), req, MAX_FORM).await?;
        // Out of the form first: it is longer than any other value may be.
        let text = taken(&mut c.params, "manifest");
        let program = h.provider.caller(&site, &c.from, &c.params).await?;
        let text = text.ok_or(wrong("manifest is missing"))?;
        let one = |says: &str| mistakes([(String::new(), says.to_owned())]);
        if text.len() > MAX_MANIFEST {
            return Ok(one("the manifest is larger than 256 kB"));
        }
        let Some(node) = json::read(text.as_bytes()) else {
            return Ok(one("this is no JSON"));
        };
        let from = (program.as_str(), address.as_str());
        match h.rights.receive(site.tenant, from, &node).await {
            Err(e) if e.kind() == Some(Kind::Conflict) => {
                let body = json!({ "error": "rights are being changed; send it again" });
                Ok(answer(StatusCode::SERVICE_UNAVAILABLE, &body))
            }
            received => Ok(told(received?)),
        }
    };
    done.await.unwrap_or_else(refused)
}

fn told(r: Received) -> Response {
    let ok = |state: &str, version: i64, accepted: Option<i64>| {
        let mut body = json!({ "state": state, "version": version });
        if let Some(accepted) = accepted {
            body["accepted"] = json!(accepted);
        }
        answer(StatusCode::OK, &body)
    };
    match r {
        Received::Accepted(version) => ok("accepted", version, None),
        Received::Waiting(version, accepted) => ok("waiting", version, accepted),
        Received::Older(version, accepted) => ok("older", version, Some(accepted)),
        Received::OtherContent => {
            let body = json!({ "error": "same version, other content" });
            answer(StatusCode::CONFLICT, &body)
        }
        Received::OtherSoftware(accepted) => {
            let body = json!({ "error": "other software", "accepted": accepted });
            answer(StatusCode::CONFLICT, &body)
        }
        Received::Refused(all) => mistakes(all.into_iter().map(|m| (m.at, m.says))),
    }
}

/// What a program says when it asks for its rights.
#[derive(Debug, PartialEq)]
struct Asked {
    told: Told,
    wait: Duration,
}

fn asked(params: &Params) -> std::result::Result<Asked, Failure> {
    let has = params.get("have")?.map(|at| {
        let (epoch, version) = at.split_once('.')?;
        Some(At {
            epoch: epoch.parse().ok()?,
            version: version.parse().ok()?,
        })
    });
    let number = |name| -> std::result::Result<Option<u64>, Failure> {
        let n = params.get(name)?.map(str::parse);
        n.transpose().map_err(|_| wrong("this is no number"))
    };
    let reads = number("reads")?.map_or(FIRST_FORMAT, |n| n.try_into().unwrap_or(i64::MAX));
    if reads < FIRST_FORMAT {
        return Err(wrong("idp writes a newer format"));
    }
    Ok(Asked {
        told: Told {
            has: has
                .map(|at| at.ok_or(wrong("have is no version")))
                .transpose()?,
            mode: match params.get("mode")? {
                Some("compare") => Mode::Compare,
                Some("idp") | None => Mode::Idp,
                Some(_) => return Err(wrong("mode is compare or idp")),
            },
            tells_where: match params.get("where")? {
                None => false,
                Some("known") => true,
                Some(_) => return Err(wrong("where is known, or left out")),
            },
            reads,
        },
        wait: Duration::from_secs(number("wait")?.unwrap_or(0).min(MAX_WAIT)),
    })
}

/// The keys that worked in a program since it asked last, or the programs. What
/// is no id is left out: nothing here may stand in the way of the rights.
fn used_programs(text: &str) -> Vec<&str> {
    text.split_ascii_whitespace().take(MAX_USED).collect()
}

fn used_keys(text: &str) -> Vec<Uuid> {
    let ids = text.split_ascii_whitespace().take(MAX_USED);
    ids.filter_map(|id| Uuid::parse_str(id).ok()).collect()
}

async fn bundle(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    Extension(Caller(address)): Extension<Caller>,
    inside: Option<Extension<Inside>>,
    req: Request,
) -> Response {
    if let Some(res) = not_here(h.everywhere, inside.as_ref()) {
        return res;
    }
    let done = async {
        let mut c = call_of(address, req, MAX_FORM).await?;
        // Out of the form first, as the manifest.
        let used = taken(&mut c.params, "used");
        let programs = taken(&mut c.params, "programs_used").unwrap_or_default();
        let program = h.provider.caller(&site, &c.from, &c.params).await?;
        let asked = asked(&c.params)?;
        let used = used_keys(used.as_deref().unwrap_or_default());
        if let Err(e) = h.agents.used(site.tenant, &program, &used).await {
            // Only a time on a page; the rights matter more.
            tracing::error!(error = %e, program, "the use of keys was not noted");
        }
        let programs = used_programs(&programs);
        if let Err(e) = h.rights.used(site.tenant, &program, &programs).await {
            tracing::error!(error = %e, program, "the use of roles was not noted");
        }
        fetched(&h, &site, program, &asked).await
    };
    done.await.unwrap_or_else(refused)
}

async fn fetched(
    h: &Handler,
    site: &Site,
    program: String,
    asked: &Asked,
) -> std::result::Result<Response, Failure> {
    let of = (site.tenant, program);
    let until = Instant::now() + asked.wait;
    let _place = if asked.wait.is_zero() {
        None
    } else {
        match Place::take(&h.waiting, of.clone()) {
            None => {
                let body = json!({ "error": "too many of this program wait already" });
                return Ok(answer(StatusCode::TOO_MANY_REQUESTS, &body));
            }
            place => place,
        }
    };
    // Before the first look, so that nothing falls in between.
    let mut ear = h.bell.ear();
    let (t, program) = (of.0, of.1.as_str());
    loop {
        let whose = (t, site.issuer.as_str());
        match h.rights.fetch(whose, program, asked.told).await? {
            Fetched::New(text) => {
                let headers = [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ];
                return Ok((headers, text).into_response());
            }
            Fetched::Nothing => {
                let body = json!({ "error": "no manifest is accepted yet" });
                return Ok(answer(StatusCode::NOT_FOUND, &body));
            }
            Fetched::Same(at) => {
                if ear.hears(t, until).await {
                    continue;
                }
                let mut res = StatusCode::NO_CONTENT.into_response();
                let at = HeaderValue::from_str(&at.to_string());
                let at = at.unwrap_or(HeaderValue::from_static(""));
                res.headers_mut().insert("idp-bundle", at);
                return Ok(res);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(text: &str) -> Params {
        let pairs = text.split('&').filter_map(|p| p.split_once('='));
        let owned = pairs.map(|(n, v)| (n.to_owned(), v.to_owned()));
        Params(owned.collect())
    }

    #[test]
    fn questions() {
        let at = |epoch, version| Some(At { epoch, version });
        let good = |text: &str| asked(&form(text)).unwrap();
        let of = |has, mode, wait| Asked {
            told: Told {
                has,
                mode,
                tells_where: false,
                reads: 1,
            },
            wait: Duration::from_secs(wait),
        };
        assert_eq!(good(""), of(None, Mode::Idp, 0));
        assert_eq!(
            good("have=4.118&wait=25&mode=compare&reads=1"),
            of(at(4, 118), Mode::Compare, 25)
        );
        assert_eq!(good("wait=9999&mode=idp"), of(None, Mode::Idp, 25));
        assert_eq!(good("reads=2").told.reads, 2);
        assert_eq!(good("reads=7").told.reads, 7);
        assert!(good("where=known").told.tells_where);
        for bad in [
            "have=4",
            "where=here",
            "have=a.b",
            "wait=-1",
            "wait=1&wait=2",
            "mode=own",
            "reads=0",
        ] {
            assert!(asked(&form(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_was_used() {
        let id = Uuid::from_u128(7);
        assert_eq!(used_keys(&format!("x {} 12", id.simple())), [id]);
        assert!(used_keys("").is_empty());
        assert_eq!(used_keys(&format!("{id} ").repeat(5000)).len(), MAX_USED);
        assert_eq!(used_programs(" digest  wiki"), ["digest", "wiki"]);
        assert_eq!(used_programs(&"a ".repeat(5000)).len(), MAX_USED);
    }
}
