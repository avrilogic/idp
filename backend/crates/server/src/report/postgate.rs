//! Passes reports to postgate, an inbox for the reports of many programs
//! (`postgate.v1.ReportService`, Connect with JSON), and reads the answers.
//! Two calls, so no package of postgate's is needed for them.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use idp_core::kernel::{Actor, Error, Kind, Result, TenantId, Time, Uuid, async_trait, refusal};
use idp_core::report::{Answer, Inbox, Report, Sort};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::format_description::well_known::Rfc3339;

const PATIENCE: Duration = Duration::from_secs(15);
/// Bytes of one answer.
const MAX_ANSWER: usize = 8 << 20;
/// Answers fetched at once.
const AT_ONCE: u32 = 100;

pub struct Client {
    http: reqwest::Client,
    url: String,
    key: String,
}

/// An error of Connect.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Refused {
    code: String,
    message: String,
}

#[derive(Deserialize)]
struct Submitted {
    number: i32,
}

/// 64-bit numbers are strings in the JSON of protobuf, and what is empty is
/// left out.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Update {
    seq: String,
    number: i32,
    reporter_ref: String,
    text: String,
    created_at: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Updates {
    updates: Vec<Update>,
}

/// The inbox gets no name and no address: this is all it knows of the person.
fn reference(a: Actor) -> String {
    format!("{}/{}", a.tenant.0, a.id)
}

fn person(reference: &str) -> Option<Actor> {
    let (tenant, id) = reference.split_once('/')?;
    Some(Actor {
        tenant: TenantId(Uuid::parse_str(tenant).ok()?),
        id: Uuid::parse_str(id).ok()?,
    })
}

fn later(why: &dyn std::fmt::Display) -> Error {
    tracing::warn!(why = %why, "the inbox for reports does not answer as it should");
    refusal(
        Kind::Precondition,
        "the report could not be sent at the moment; nothing is lost, try again in a minute",
    )
}

impl Client {
    pub fn new(url: &str, key: &str) -> Result<Client> {
        Ok(Client {
            http: reqwest::Client::builder()
                .user_agent("idp")
                .timeout(PATIENCE)
                .no_proxy()
                // The key goes to the address the operator has set, and
                // nowhere else.
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            url: url.to_owned(),
            key: key.to_owned(),
        })
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, what: &impl Serialize) -> Result<T> {
        let address = format!("{}/postgate.v1.ReportService/{method}", self.url);
        let asked = self.http.post(address).bearer_auth(&self.key);
        let asked = asked
            .header("connect-protocol-version", "1")
            .header("content-type", "application/json")
            .body(serde_json::to_vec(what)?);
        let mut res = asked.send().await.map_err(|e| later(&e.without_url()))?;
        let mut body: Vec<u8> = vec![];
        while let Some(part) = res.chunk().await.map_err(|e| later(&e.without_url()))? {
            body.extend_from_slice(&part);
            if body.len() > MAX_ANSWER {
                return Err(later(&"the answer is too long"));
            }
        }
        if res.status() == StatusCode::OK {
            return serde_json::from_slice(&body).map_err(|e| later(&e));
        }
        // The error page of a proxy is no JSON.
        let refused: Refused = serde_json::from_slice(&body).unwrap_or_default();
        if refused.code == "invalid_argument" {
            let why = format!("the inbox does not take this: {}", refused.message);
            return Err(refusal(Kind::Invalid, why));
        }
        let (code, said) = (refused.code, refused.message);
        Err(later(&format!("{method}: {} {code} {said}", res.status())))
    }
}

#[async_trait]
impl Inbox for Client {
    async fn submit(&self, from: Actor, r: &Report) -> Result<i32> {
        let mut what = json!({
            "requestId": r.request,
            "kind": match r.sort {
                Sort::Bug => "KIND_BUG",
                Sort::Idea => "KIND_IDEA",
                Sort::Question => "KIND_QUESTION",
            },
            "source": "SOURCE_PERSON",
            "title": r.title,
            "text": r.text,
            "reporter": { "ref": reference(from) },
            "client": "web",
            "appVersion": crate::VERSION,
            "page": r.page,
            "browser": r.browser,
        });
        if !r.picture.is_empty() {
            what["screenshot"] = STANDARD.encode(&r.picture).into();
        }
        let done: Submitted = self.call("SubmitReport", &what).await?;
        Ok(done.number)
    }

    async fn answers(&self, after: i64) -> Result<Vec<Answer>> {
        let what = json!({ "after": after.to_string(), "limit": AT_ONCE });
        let found: Updates = self.call("PullUpdates", &what).await?;
        let read = |u: Update| {
            Ok(Answer {
                cursor: u.seq.parse().map_err(|e| later(&e))?,
                number: u.number,
                to: person(&u.reporter_ref),
                text: u.text,
                at: Time::parse(&u.created_at, &Rfc3339).map_err(|e| later(&e))?,
            })
        };
        found.updates.into_iter().map(read).collect()
    }
}
