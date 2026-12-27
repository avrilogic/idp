//! A program that has no kit asks whether somebody may do something in it, over
//! the Authorization API 1.0 (AuthZEN) of the OpenID Foundation
//! (specs/006-machines-and-agents/contracts/http.md). Only beside idp, only with
//! a token of its own, and only about itself.

use std::net::IpAddr;
use std::sync::Arc;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use idp_core::kernel::Uuid;
use idp_core::permission::{
    Answers, Asker, Circumstances, Factor, Question, Service, Thing, Verdict,
};
use idp_core::provider::{self, ASK_SCOPE, Site};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::provider::http::{Asked, answer, bearer, broken, cached, no_token};
use crate::rights::only_inside;

/// What the internal name of a tenant serves of these.
pub const INTERNAL: &[&str] = &[ABOUT, ONE, MANY];

const ABOUT: &str = "/.well-known/authzen-configuration";
const ONE: &str = "/access/v1/evaluation";
const MANY: &str = "/access/v1/evaluations";

/// Bytes of a question at most, and how many of them at once.
const MAX_ASKED: usize = 256 << 10;
const MAX_QUESTIONS: usize = 1000;
/// Comes back as it was sent, so that a program can match its logs.
const REQUEST: &str = "x-request-id";

#[derive(Clone)]
pub struct Handler {
    pub provider: Arc<provider::Service>,
    pub rights: Arc<Service>,
    /// In development also at the public address.
    pub everywhere: bool,
}

/// Needs a [`Site`] and an [`Asked`].
pub fn router(h: Handler) -> Router {
    Router::new()
        .route(ABOUT, get(about))
        .route(ONE, post(one))
        .route(MANY, post(many))
        .layer(middleware::from_fn_with_state(h.everywhere, only_inside))
        .with_state(h)
}

async fn about(Extension(Asked(asked)): Extension<Asked>) -> Response {
    cached(&json!({
        "policy_decision_point": asked,
        "access_evaluation_endpoint": format!("{asked}{ONE}"),
        "access_evaluations_endpoint": format!("{asked}{MANY}"),
    }))
}

fn bad(text: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, text).into_response()
}

/// The question itself, and what is needed to answer it.
struct Come {
    program: String,
    answers: Answers,
    body: Value,
}

async fn come(h: &Handler, site: &Site, req: Request) -> Result<Come, Response> {
    let token = bearer(req.headers()).ok_or_else(|| no_token("Bearer"))?;
    let found = h.provider.holder(site.tenant, token).await;
    let own = found.map_err(|e| broken(&e))?;
    let own = own.ok_or_else(|| no_token("Bearer error=\"invalid_token\""))?;
    if !own.scopes.iter().any(|s| s == ASK_SCOPE) {
        let text = "the token needs the scope access.evaluate";
        return Err((StatusCode::FORBIDDEN, text).into_response());
    }
    let body = to_bytes(req.into_body(), MAX_ASKED).await;
    let body = body.map_err(|_| bad("the question is too long"))?;
    let body = serde_json::from_slice(&body).map_err(|_| bad("this is no JSON"))?;
    let answers = h.rights.answers(site.tenant, &own.client).await;
    Ok(Come {
        answers: answers.map_err(|e| broken(&e))?,
        program: own.client,
        body,
    })
}

/// Gives the answer with the number under which the question came.
fn back(headers: &HeaderMap, mut res: Response) -> Response {
    if let Some(number) = headers.get(REQUEST) {
        res.headers_mut().insert(REQUEST, number.clone());
    }
    res
}

async fn one(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let done = async {
        let come = come(&h, &site, req).await?;
        let decision = decide(&come.answers, &come.program, come.body).map_err(bad)?;
        Ok(answer(StatusCode::OK, &decision))
    };
    back(&headers, done.await.unwrap_or_else(|res: Response| res))
}

async fn many(
    State(h): State<Handler>,
    Extension(site): Extension<Site>,
    headers: HeaderMap,
    req: Request,
) -> Response {
    let done = async {
        let come = come(&h, &site, req).await?;
        let decisions = decide_all(&come.answers, &come.program, come.body).map_err(bad)?;
        Ok(answer(StatusCode::OK, &decisions))
    };
    back(&headers, done.await.unwrap_or_else(|res: Response| res))
}

#[derive(Deserialize)]
struct Asks {
    subject: Entity,
    action: Named,
    resource: Entity,
    #[serde(default)]
    context: Context,
}

#[derive(Deserialize)]
struct Entity {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(default)]
    properties: Properties,
}

#[derive(Default, Deserialize)]
struct Properties {
    /// What the thing lies in, the nearest first.
    #[serde(default, rename = "in")]
    lies_in: Vec<Inner>,
}

#[derive(Deserialize)]
struct Inner {
    #[serde(rename = "type")]
    kind: String,
    id: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

/// Where the person is, when they signed in and with what. Left out: not known,
/// and so not met.
#[derive(Default, Deserialize)]
struct Context {
    address: Option<IpAddr>,
    /// Seconds since 1970.
    signed_in_at: Option<i64>,
    signed_in_with: Option<String>,
}

const UNREADABLE: &str = "subject, action and resource are needed, as in the Authorization API 1.0";

fn decide(answers: &Answers, program: &str, body: Value) -> Result<Value, &'static str> {
    let q: Asks = serde_json::from_value(body).map_err(|_| UNREADABLE)?;
    let who = match q.subject.kind.as_str() {
        "user" => Asker::Person(&q.subject.id),
        // What is no id is no key.
        "key" => Asker::Key(Uuid::parse_str(&q.subject.id).unwrap_or_default()),
        _ => return Err("the type of the subject is user or key"),
    };
    let things = match q.resource.kind.as_str() {
        "program" if q.resource.id == program => vec![],
        "program" => return Err("a program asks about itself only"),
        kind => {
            let within = q.resource.properties.lies_in.iter();
            let within = within.map(|i| Thing::new(&i.kind, &i.id));
            let thing = Thing::new(kind, &q.resource.id);
            std::iter::once(thing).chain(within).collect()
        }
    };
    let since = |at: i64| answers.now.unix_timestamp().saturating_sub(at);
    let question = Question {
        who,
        action: &q.action.name,
        things,
        circumstances: Circumstances {
            from: q.context.address,
            signed_in: q.context.signed_in_at.map(since),
            with: match q.context.signed_in_with.as_deref() {
                None => None,
                Some("password") => Some(Factor::Password),
                Some("second_factor") => Some(Factor::SecondFactor),
                Some("passkey") => Some(Factor::Passkey),
                Some(_) => return Err("signed_in_with is password, second_factor or passkey"),
            },
            ..Circumstances::default()
        },
    };
    Ok(written(answers.to(&question)))
}

fn written(v: Verdict) -> Value {
    let (reason, needs, rule) = match v {
        Verdict::Yes => return json!({ "decision": true }),
        Verdict::Needs(factor, rule) => ("needs", Some(factor.word()), rule),
        Verdict::No(word, rule) => (word, None, rule),
    };
    let mut context = json!({ "reason": reason });
    if let Some(needs) = needs {
        context["needs"] = json!(needs);
    }
    if let Some(rule) = rule {
        context["rule"] = json!(rule);
    }
    json!({ "decision": false, "context": context })
}

/// Several at once. What stands beside them counts for each that does not say
/// it itself.
fn decide_all(answers: &Answers, program: &str, body: Value) -> Result<Value, &'static str> {
    let Value::Object(mut common) = body else {
        return Err(UNREADABLE);
    };
    let all = match common.remove("evaluations") {
        None => vec![],
        Some(Value::Array(all)) => all,
        Some(_) => return Err("evaluations is a list"),
    };
    if all.is_empty() {
        return decide(answers, program, Value::Object(common));
    }
    if all.len() > MAX_QUESTIONS {
        return Err("too many questions at once");
    }
    let options = common.remove("options").unwrap_or_default();
    let stops = match options.get("evaluations_semantic").and_then(Value::as_str) {
        None | Some("execute_all") => None,
        Some("deny_on_first_deny") => Some(false),
        Some("permit_on_first_permit") => Some(true),
        Some(_) => return Err("this evaluations_semantic is not known"),
    };
    let mut decisions = vec![];
    for one in all {
        let decision = decide(answers, program, with(&common, one)).unwrap_or_else(|text| {
            let error = json!({ "status": 400, "message": text });
            json!({ "decision": false, "context": { "error": error } })
        });
        let yes = decision["decision"] == json!(true);
        decisions.push(decision);
        if stops == Some(yes) {
            break;
        }
    }
    Ok(json!({ "evaluations": decisions }))
}

fn with(common: &Map<String, Value>, one: Value) -> Value {
    let Value::Object(own) = one else {
        return one;
    };
    let mut all = common.clone();
    all.extend(own);
    Value::Object(all)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use idp_core::kernel::Time;
    use idp_rights::{Action, Condition, Grant, Level, Proof, Rights, Rule, What, Whom};

    use super::*;

    const CONTRACT: &str = include_str!("../../../../specs/004-permissions/contracts/http.md");
    const CASES: &str = include_str!("../../../../specs/004-permissions/contracts/cases.json");

    fn text(v: &Value) -> String {
        v.as_str().unwrap().to_owned()
    }

    fn texts<C: FromIterator<String>>(v: &Value) -> C {
        v.as_array().into_iter().flatten().map(text).collect()
    }

    fn map<T>(v: &Value, read: impl Fn(&Value) -> T) -> BTreeMap<String, T> {
        let all = v.as_object().unwrap().iter();
        all.map(|(name, v)| (name.clone(), read(v))).collect()
    }

    fn level(v: &Value) -> Level {
        match v.as_str().unwrap() {
            "read" => Level::Read,
            "change" => Level::Change,
            _ => Level::Manage,
        }
    }

    fn rule(v: &Value) -> Rule {
        let unless = v["unless"].as_array().unwrap().iter().map(|c| {
            if let Some(within) = c["signed_in_within"].as_i64() {
                return Condition::Within(within);
            }
            if c["signed_in_with"] == json!("passkey") {
                return Condition::With(Factor::Passkey);
            }
            let ranges: Vec<String> = texts(&c["network"]);
            Condition::Network(ranges.iter().map(|r| r.parse().unwrap()).collect())
        });
        Rule {
            id: text(&v["id"]),
            who: match &v["who"] {
                Value::String(s) if s == "keys" => Whom::Keys,
                Value::String(_) => Whom::Everybody,
                these => Whom::People(texts(&these["people"])),
            },
            what: match &v["what"] {
                w if w["level"].is_string() => What::From(level(&w["level"])),
                w if w["actions"].is_array() => What::Actions(texts(&w["actions"])),
                _ => What::Everything,
            },
            unless: unless.collect(),
        }
    }

    /// The bundle of the contract, as a kit reads it.
    fn rights() -> Rights {
        let json = CONTRACT
            .split("```json")
            .find(|part| part.contains("\"people\": {"));
        let bundle: Value =
            serde_json::from_str(json.unwrap().split("```").next().unwrap()).unwrap();
        Rights {
            actions: map(&bundle["actions"], |a| Action {
                on: texts(&a["on"]),
                proof: match a["proof"].as_str() {
                    None => None,
                    Some("again") => Some(Proof::Again),
                    Some(_) => Some(Proof::SecondFactor),
                },
                person_only: a["person_only"] == json!(true),
                ..Action::new(level(&a["level"]))
            }),
            things: map(&bundle["things"], texts),
            roles: map(&bundle["roles"], texts),
            everyone: texts(&bundle["everyone"]),
            people: map(&bundle["people"], |all| {
                let grant = |g: &Value| Grant {
                    until: g["until"].as_i64(),
                    on: g["on"]
                        .is_object()
                        .then(|| Thing::new(text(&g["on"]["kind"]), text(&g["on"]["id"]))),
                    ..Grant::new(text(&g["id"]), text(&g["role"]))
                };
                all.as_array().unwrap().iter().map(grant).collect()
            }),
            rules: bundle["rules"]
                .as_array()
                .unwrap()
                .iter()
                .map(rule)
                .collect(),
            ..Rights::default()
        }
    }

    /// The question of a case as a program without a kit sends it.
    fn question(case: &Value, now: &Value) -> Value {
        let things: Vec<String> = texts(&case["thing"]);
        let entity = |s: &String| {
            let (kind, id) = s.split_once(':').unwrap();
            json!({ "type": kind, "id": id })
        };
        let resource = match things.split_first() {
            None => json!({ "type": "program", "id": "notes" }),
            Some((first, rest)) => {
                let mut thing = entity(first);
                let within: Vec<Value> = rest.iter().map(entity).collect();
                thing["properties"] = json!({ "in": within });
                thing
            }
        };
        let signed_in = now["signed_in"].as_i64();
        let at = signed_in.map(|ago| now["time"].as_i64().unwrap() - ago);
        let subject = match case["key"].is_null() {
            true => json!({ "type": "user", "id": case["who"] }),
            false => json!({ "type": "key", "id": Uuid::from_u128(1).simple().to_string() }),
        };
        json!({
            "subject": subject,
            "action": { "name": case["action"] },
            "resource": resource,
            "context": {
                "address": now["from"],
                "signed_in_at": at,
                "signed_in_with": now["with"],
            },
        })
    }

    /// FR-507: the same answers as those of the kits for the shared cases, but
    /// for the three about idp being away.
    #[test]
    fn the_shared_cases() {
        let cases: Value = serde_json::from_str(CASES).unwrap();
        let mut asked = 0;
        for case in cases["cases"].as_array().unwrap() {
            let own = case["now"].as_object().cloned().unwrap_or_default();
            if own.contains_key("heard") {
                continue;
            }
            let now = with(cases["now"].as_object().unwrap(), Value::Object(own));
            let rights = rights();
            let list = match &case["key"] {
                Value::String(_) => rights.actions.keys().cloned().collect(),
                list => texts(list),
            };
            let answers = Answers {
                keys: [(Uuid::from_u128(1), (text(&case["who"]), list))].into(),
                rights,
                now: Time::from_unix_timestamp(now["time"].as_i64().unwrap()).unwrap(),
            };
            let said = decide(&answers, "notes", question(case, &now)).unwrap();
            let context = &said["context"];
            let said = match said["decision"] == json!(true) {
                true => "yes".to_owned(),
                false => {
                    let words = ["reason", "needs", "rule"].map(|w| context[w].as_str());
                    words.into_iter().flatten().collect::<Vec<_>>().join(":")
                }
            };
            let is = text(&case["is"]);
            let is = is.strip_prefix("no:").unwrap_or(&is);
            let is = if is.starts_with("yes:") { "yes" } else { is };
            assert_eq!(said, is, "{}", case["says"]);
            asked += 1;
        }
        assert!(asked > 25, "{asked}");
    }

    #[test]
    fn several_at_once() {
        let answers = Answers {
            rights: rights(),
            keys: BTreeMap::new(),
            now: Time::from_unix_timestamp(1_800_000_000).unwrap(),
        };
        let ask = |actions: &[&str], semantic: Option<&str>| {
            let each = actions
                .iter()
                .map(|name| json!({ "action": { "name": name } }));
            let mut body = json!({
                "subject": { "type": "user", "id": "ada" },
                "resource": { "type": "notebook", "id": "42" },
                "evaluations": each.collect::<Vec<_>>(),
            });
            if let Some(semantic) = semantic {
                body["options"] = json!({ "evaluations_semantic": semantic });
            }
            let said = decide_all(&answers, "notes", body).unwrap();
            let all = said["evaluations"].as_array().unwrap().clone();
            let yes = all.iter().map(|d| d["decision"].as_bool().unwrap());
            yes.collect::<Vec<_>>()
        };
        let all = ["notebook.read", "page.print", "page.edit"];
        assert_eq!(ask(&all, None), [true, false, true]);
        assert_eq!(ask(&all, Some("deny_on_first_deny")), [true, false]);
        assert_eq!(ask(&all, Some("permit_on_first_permit")), [true]);

        let one = json!({
            "subject": { "type": "user", "id": "ada" },
            "action": { "name": "notebook.read" },
            "resource": { "type": "notebook", "id": "42" },
        });
        let said = decide_all(&answers, "notes", one.clone()).unwrap();
        assert_eq!(
            said,
            json!({ "decision": true }),
            "without a list it is one"
        );

        let mut other = one.clone();
        other["resource"] = json!({ "type": "program", "id": "wiki" });
        assert!(decide(&answers, "notes", other.clone()).is_err());
        let body = json!({ "evaluations": [other, one, 7] });
        let said = decide_all(&answers, "notes", body).unwrap();
        assert_eq!(said["evaluations"][0]["context"]["error"]["status"], 400);
        assert_eq!(said["evaluations"][1]["decision"], true);
        assert_eq!(said["evaluations"][2]["decision"], false);
    }
}
