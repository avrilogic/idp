//! `idp outpost`: idp in another role, beside a reverse proxy
//! (docu/outposts.md). It has no database and is a program like any other.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use idp_core::kernel::{Kind, Result, refusal};
use idp_kit::{About, Idp};
use tokio::net::TcpListener;

use super::guarded::{Outpost, log};
use super::state::{Slot, State};
use super::{door, signin};

/// Every setting of an outpost; docu/configuration.md describes them.
#[derive(Clone, Debug)]
pub struct Settings {
    pub listen: String,
    /// The line that joins it; not needed any more afterwards.
    pub line: Option<String>,
    pub file: PathBuf,
}

/// What an outpost says about itself when it joins.
pub(super) fn about() -> About {
    About {
        // It has none; the kit wants one.
        redirect: "https://outpost.invalid/".into(),
        after_logout: None,
        backchannel_logout: None,
        name: None,
        software: crate::outposts::SOFTWARE.into(),
        version: crate::VERSION.into(),
        accounts: vec![],
    }
}

pub fn router(outpost: &Arc<Outpost>) -> Router {
    door::router(outpost.clone())
        .merge(signin::router(outpost.clone()))
        // It works also while idp is away.
        .route("/healthz", get(|| async { "ok" }))
        .fallback(|| async { (StatusCode::NOT_FOUND, "not found") })
}

/// Runs the outpost until `stop`.
pub async fn run(s: &Settings, stop: impl Future<Output = ()> + Send + 'static) -> Result<()> {
    let state = Arc::new(State::open(&s.file)?);
    if state.now().own.is_none() && s.line.is_none() {
        let text = "this outpost has not joined yet: IDP_OUTPOST_LINE needs the line that \
                    idp shows under Administration, Outposts";
        return Err(refusal(Kind::Precondition, text));
    }
    let slot = Slot {
        state: state.clone(),
        of: None,
    };
    // It joins in the background, and tries again until idp answers.
    let joins = Idp::open(s.line.as_deref(), about(), slot, log("joining")).await?;
    let outpost = Arc::new(Outpost::open(state, joins).await?);
    let listener = TcpListener::bind(&s.listen).await?;
    tracing::info!(addr = %s.listen, version = crate::VERSION, "the outpost is listening");
    let served = axum::serve(listener, router(&outpost)).with_graceful_shutdown(stop);
    tokio::select! {
        served = async { served.await } => Ok(served?),
        () = outpost.listen() => Ok(()),
        () = outpost.tidy() => Ok(()),
    }
}
