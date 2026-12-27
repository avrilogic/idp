//! What the instances and the witness say to each other: plain JSON over TLS
//! between two of the same program. Everybody proves who they are first
//! (`tls.rs`).

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Request, State as Of};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use connectrpc::server::PeerCerts;
use idp_core::instance::{Alone, Ask, Line, Number, Standing};
use idp_core::kernel::{Kind, Result, Time, refusal};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

use super::tls::{Known, Who};

const PATIENCE: Duration = Duration::from_secs(2);
/// A hand-over closes, waits for the copy, and for the other one to open.
const ORDER: Duration = Duration::from_secs(150);

/// What an instance says about itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub instance: Number,
    pub version: String,
    /// The newest migration that this program knows.
    pub newest: i64,
    /// Which installation its database belongs to, and the last migration there.
    pub which: Option<String>,
    pub schema: Option<i64>,
    pub term: Option<i64>,
    pub writer: Number,
    pub alone_since: Option<i64>,
    pub alone_by_person: bool,
    /// Its database takes changes, or follows the other one.
    pub writes: bool,
    pub streams: bool,
    /// It answers people, or is about to.
    pub open: bool,
    /// And has begun to.
    pub answers: bool,
    /// Why not.
    pub closed: String,
    /// The writer: a change waits for the copy, and the copy has everything.
    pub waits: bool,
    pub copy_there: bool,
    /// The copy: when the last change was made that is here, and how far it is
    /// in what the writer has written.
    pub last: Option<i64>,
    pub reached: Option<i64>,
    /// The sealing keys it has, and why it could not take over now.
    pub keys: Vec<String>,
    pub unfit: Option<String>,
    /// Only for a command on the same machine.
    pub other: Option<Box<State>>,
    pub witness: Option<String>,
}

impl State {
    pub fn standing(&self) -> Option<Standing> {
        let time = |at| Time::from_unix_timestamp(at).unwrap_or(Time::UNIX_EPOCH);
        Some(Standing {
            term: self.term?,
            writer: self.writer,
            alone: self.alone_since.map(|at| Alone {
                since: time(at),
                by_person: self.alone_by_person,
            }),
        })
    }
}

/// The line of the witness, as it travels and as it lies in its file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Written {
    term: i64,
    writer: Number,
    alone: bool,
    taken: Vec<i64>,
}

impl From<&Line> for Written {
    fn from(l: &Line) -> Written {
        Written {
            term: l.term,
            writer: l.writer,
            alone: l.alone,
            taken: l.taken.iter().map(|at| at.unix_timestamp()).collect(),
        }
    }
}

impl Written {
    pub fn read(self) -> Result<Line> {
        let taken = self.taken.into_iter().map(Time::from_unix_timestamp);
        Ok(Line {
            term: self.term,
            writer: self.writer,
            alone: self.alone,
            taken: taken.collect::<std::result::Result<_, _>>()?,
        })
    }
}

/// An instance tells the witness how it stands and hears its line.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Report {
    pub term: i64,
    /// It writes, and its changes are confirmed.
    pub working: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    TakeOver { term: i64 },
    Is { term: i64, alone: bool },
}

impl From<Ask> for Wish {
    fn from(ask: Ask) -> Wish {
        match ask {
            Ask::TakeOver { term } => Wish::TakeOver { term },
            Ask::Is { term, alone } => Wish::Is { term, alone },
        }
    }
}

impl From<Wish> for Ask {
    fn from(wish: Wish) -> Ask {
        match wish {
            Wish::TakeOver { term } => Ask::TakeOver { term },
            Wish::Is { term, alone } => Ask::Is { term, alone },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Answer {
    pub line: Written,
    /// Why the line stayed as it was.
    pub refused: Option<String>,
}

/// Whoever answers: an instance or the witness.
#[idp_core::kernel::async_trait]
pub trait Answers: Send + Sync + 'static {
    async fn state(&self, _: Who) -> Option<State> {
        None
    }
    /// What a person wants, from a command on this machine.
    async fn order(&self, _: &str) -> Result<String> {
        Err(refusal(Kind::NotFound, "nobody here does that"))
    }
    async fn report(&self, _: Number, _: Report) -> Option<Written> {
        None
    }
    async fn ask(&self, _: Number, _: Wish) -> Result<Answer> {
        Err(refusal(Kind::NotFound, "this is not the witness"))
    }
}

fn json(value: &impl Serialize) -> Response {
    match serde_json::to_vec(value) {
        Ok(text) => text.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn found<T: Serialize>(value: Option<T>) -> Response {
    value.map_or(StatusCode::NOT_FOUND.into_response(), |v| json(&v))
}

fn done<T>(done: Result<T>, say: impl Fn(&T) -> Response) -> Response {
    match done {
        Ok(value) => say(&value),
        Err(e) => (StatusCode::CONFLICT, e.to_string()).into_response(),
    }
}

/// Serves until `stop`.
pub async fn serve<A: Answers>(
    listener: TcpListener,
    known: Arc<Known>,
    key_file: &str,
    answers: Arc<A>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let tls = known.server(key_file)?;
    let router =
        Router::new()
            .route(
                "/state",
                get(
                    |Of(a): Of<Arc<A>>, Extension(who): Extension<Who>| async move {
                        found(a.state(who).await)
                    },
                ),
            )
            .route(
                "/order/{what}",
                post(
                    |Of(a): Of<Arc<A>>,
                     Extension(who): Extension<Who>,
                     Path(what): Path<String>| async move {
                        match who {
                            Who::Me => {
                                done(a.order(&what).await, |text| text.clone().into_response())
                            }
                            _ => StatusCode::FORBIDDEN.into_response(),
                        }
                    },
                ),
            )
            .route(
                "/report",
                post(
                    |Of(a): Of<Arc<A>>, Extension(who): Extension<Who>, body: Bytes| async move {
                        match (who, serde_json::from_slice(&body)) {
                            (Who::Instance(n), Ok(report)) => found(a.report(n, report).await),
                            _ => StatusCode::BAD_REQUEST.into_response(),
                        }
                    },
                ),
            )
            .route(
                "/ask",
                post(
                    |Of(a): Of<Arc<A>>, Extension(who): Extension<Who>, body: Bytes| async move {
                        match (who, serde_json::from_slice(&body)) {
                            (Who::Instance(n), Ok(wish)) => done(a.ask(n, wish).await, json),
                            _ => StatusCode::BAD_REQUEST.into_response(),
                        }
                    },
                ),
            )
            .with_state(answers)
            .layer(middleware::from_fn_with_state(known, recognise));
    connectrpc::axum::serve_tls(listener, router, Arc::new(tls))
        .with_graceful_shutdown(stop)
        .await?;
    Ok(())
}

/// Says who it is, by the certificate that TLS has checked.
async fn recognise(Of(known): Of<Arc<Known>>, mut req: Request, next: Next) -> Response {
    let first = req.extensions().get::<PeerCerts>();
    let first = first.and_then(|certs| certs.0.first().cloned());
    let Some(who) = first.and_then(|c| known.who(&c)) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    req.extensions_mut().insert(who);
    next.run(req).await
}

/// Asks another one.
#[derive(Clone)]
pub struct Caller {
    http: reqwest::Client,
    base: String,
}

impl Caller {
    pub fn new(known: &Arc<Known>, key_file: &str, address: &str) -> Result<Caller> {
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(known.client(key_file)?)
            .timeout(PATIENCE)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none());
        Ok(Caller {
            http: http.build()?,
            base: format!("https://{address}"),
        })
    }

    async fn read<T: DeserializeOwned>(req: reqwest::RequestBuilder) -> Result<T> {
        let res = req.send().await?.error_for_status()?;
        Ok(serde_json::from_slice(&res.bytes().await?)?)
    }

    pub async fn state(&self) -> Result<State> {
        Caller::read(self.http.get(format!("{}/state", self.base))).await
    }

    pub async fn order(&self, what: &str) -> Result<String> {
        let req = self.http.post(format!("{}/order/{what}", self.base));
        let res = req.timeout(ORDER).send().await?;
        let (status, text) = (res.status(), res.text().await?);
        match status.is_success() {
            true => Ok(text),
            false => Err(refusal(Kind::Precondition, text)),
        }
    }

    pub async fn report(&self, report: Report) -> Result<Line> {
        let req = self.http.post(format!("{}/report", self.base));
        let line: Written = Caller::read(req.body(serde_json::to_vec(&report)?)).await?;
        line.read()
    }

    pub async fn ask(&self, ask: Ask) -> Result<(Line, Option<String>)> {
        let req = self.http.post(format!("{}/ask", self.base));
        let body = serde_json::to_vec(&Wish::from(ask))?;
        let answer: Answer = Caller::read(req.body(body)).await?;
        Ok((answer.line.read()?, answer.refused))
    }
}
