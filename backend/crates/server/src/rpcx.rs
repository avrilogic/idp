//! What every Connect service shares: the one place that turns errors into
//! Connect codes, ids and times.

use std::net::IpAddr;

use buffa_types::google::protobuf::Timestamp;
use connectrpc::{ConnectError, ErrorCode, Payload, RequestContext};
use http::HeaderValue;
use idp_core::kernel::{Actor, Admin, Error, Kind, Origin, TenantId, Time, Uuid, refusal};

/// A refusal keeps its text; a fault is logged and answered without details.
pub fn to_connect(e: Error) -> ConnectError {
    let (kind, msg) = match e {
        Error::Refusal { kind, msg } => (kind, msg),
        Error::Fault(e) => {
            tracing::error!(error = %e, "request failed");
            return ConnectError::internal("internal error");
        }
    };
    let code = match kind {
        Kind::Invalid => ErrorCode::InvalidArgument,
        Kind::NotFound => ErrorCode::NotFound,
        Kind::Unauthenticated => ErrorCode::Unauthenticated,
        Kind::Forbidden | Kind::Unproven => ErrorCode::PermissionDenied,
        Kind::Exists => ErrorCode::AlreadyExists,
        Kind::Precondition => ErrorCode::FailedPrecondition,
        Kind::Conflict => ErrorCode::Aborted,
        Kind::Exhausted => ErrorCode::ResourceExhausted,
        Kind::Away => ErrorCode::Unavailable,
    };
    let mut e = ConnectError::new(code, msg);
    if kind == Kind::Unproven {
        // The page asks the person, and makes the call once more.
        let yes = HeaderValue::from_static("yes");
        e.response_headers_mut().insert("idp-confirm", yes);
    }
    e
}

/// What comes out when a call that may change rights is weighed (T40).
pub struct Weighed {
    /// The state of rights for which that is true. The store writes the change
    /// only if it is still the state then.
    pub seen: i64,
    /// Somebody gets more that manages.
    pub confirm: bool,
    /// The administrator read the effect for this state, and for no other.
    pub read: bool,
}

/// Weighs calls. The guard asks it before it lets one through; it knows
/// nothing of roles itself.
#[connectrpc::async_trait]
pub trait Weigher: Send + Sync {
    async fn weigh(&self, t: TenantId, path: &str, call: &Payload)
    -> Result<Weighed, ConnectError>;
}

/// The number under which an act is confirmed, in both directions.
pub const ACT: &str = "idp-act";

/// Refuses an act until the person has confirmed it under this number.
pub fn after(act: Uuid) -> ConnectError {
    let mut e = ConnectError::new(
        ErrorCode::PermissionDenied,
        "please confirm this with your passkey or your authenticator app",
    );
    if let Ok(act) = HeaderValue::from_str(&act.to_string()) {
        e.response_headers_mut().insert(ACT, act);
    }
    e
}

/// Parses an id of a request. What is no id cannot exist.
pub fn id(s: &str) -> Result<Uuid, ConnectError> {
    Uuid::parse_str(s).map_err(|_| {
        to_connect(refusal(
            Kind::NotFound,
            format!("there is nothing with the id {s:?}"),
        ))
    })
}

/// Parses the ids of a request.
pub fn ids<'a>(all: impl IntoIterator<Item = &'a str>) -> Result<Vec<Uuid>, ConnectError> {
    all.into_iter().map(id).collect()
}

/// The signed-in person who makes a call, for modules that do not know
/// accounts.
pub fn actor(ctx: &RequestContext) -> Result<Actor, ConnectError> {
    ctx.extensions().get().copied().ok_or_else(|| {
        tracing::error!("a call without a session");
        ConnectError::internal("internal error")
    })
}

/// The same with the network address, for the log.
pub fn origin(ctx: &RequestContext) -> Result<&Origin, ConnectError> {
    ctx.extensions().get().ok_or_else(|| {
        tracing::error!("a call without an origin");
        ConnectError::internal("internal error")
    })
}

/// Where the person who makes a call is, and how they signed in. The guard has
/// put it there.
#[derive(Clone, Copy, Debug)]
pub struct Stands {
    pub at: Option<IpAddr>,
    pub signed_in_at: Time,
    /// In the words that programs read: `1`, `2` or `phr`.
    pub strength: &'static str,
    /// Whether they have shown lately that it is them, as well as they can.
    pub proved: bool,
}

/// The administrator who makes a call. The guard has put them there, for
/// exactly the calls that `access.rs` says.
pub fn admin(ctx: &RequestContext) -> Result<&Admin, ConnectError> {
    ctx.extensions().get().ok_or_else(|| {
        tracing::error!("a call for administrators came without one");
        ConnectError::internal("internal error")
    })
}

/// Converts a time.
pub fn time(t: Time) -> Timestamp {
    Timestamp {
        seconds: t.unix_timestamp(),
        nanos: t.nanosecond().cast_signed(),
        ..Default::default()
    }
}
