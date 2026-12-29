//! Programs that let people sign in with idp: OpenID Connect
//! (specs/001-accounts-and-oidc/contracts/http.md).
//!
//! [`Client`] is the aggregate of a program. A [`ServiceSession`] says that
//! somebody is signed in there; it belongs to the browser's session at idp and
//! ends with it.

mod asking;
mod authorize;
mod claims;
mod client;
mod connect;
mod grant;
mod logout;
mod moving;
mod pairing;
mod ports;
mod programs;
mod request;
mod token;

use std::sync::Arc;

use crate::kernel::{Clock, Error, Ids, TenantId, Time, Uuid};

pub use asking::{Asking, AskingData};
pub use authorize::{Outcome, Reason, Waiting};
pub use claims::{Claims, SCOPES, Value};
pub use client::{Access, Client, Data, Known, New, Proof, Secret, Settings};
pub use connect::{Knock, Registered};
pub use grant::{AccessToken, CODE_KEPT, Code, ServiceSession, TOKEN_LENGTH, Unheard, Visit};
pub use logout::{Farewell, Goodbye, Logout, Told};
pub use moving::{Moved, Purpose, Typing, Waits};
pub use pairing::{
    NewPairing, PAIRING_KEPT, Pairing, PairingData, Registration, Software, State as PairingState,
};
pub use ports::{
    Assertion, Hint, Messenger, Offer, People, Person, Proven, Secrets, Signer, Sort, Store,
};
pub use request::{PUSHED_LENGTH, Params, REQUEST_LENGTH, STRENGTHS, Stored};
pub use token::{ASK_SCOPE, CHANNEL_SCOPE, Credentials, OWN_SCOPES, OwnToken, Tokens};

/// The use cases of programs and of the standard's endpoints.
pub struct Service {
    pub store: Arc<dyn Store>,
    pub people: Arc<dyn People>,
    pub secrets: Arc<dyn Secrets>,
    pub signer: Arc<dyn Signer>,
    pub messenger: Arc<dyn Messenger>,
    pub now: Clock,
    pub new_id: Ids,
}

/// Whom a request is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub tenant: TenantId,
    /// The public address, e.g. `https://id.example.org`. It is in every token,
    /// under whichever name idp was called.
    pub issuer: String,
    /// Whether programs may ask to be connected without a pairing key.
    pub may_ask: bool,
}

/// The browser that comes with a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Visitor {
    /// The token that says which browser it is.
    pub browser: String,
    pub address: String,
    /// Who is signed in to idp with it.
    pub login: Option<Login>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub account: Uuid,
    pub session: Uuid,
    pub signed_in_at: Time,
    /// How strongly, and with what (docu/accounts.md, "Ways to sign in").
    pub acr: String,
    pub amr: Vec<String>,
}

/// A refusal in the words of the standard: a code for the program, a text for
/// whoever builds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    pub text: &'static str,
}

/// Why a program does not get what it asked for.
#[derive(Debug)]
pub enum Failure {
    Problem(Problem),
    Fault(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Failure::Fault(e)
    }
}

impl From<Problem> for Failure {
    fn from(p: Problem) -> Self {
        Failure::Problem(p)
    }
}

fn problem(code: &'static str, text: &'static str) -> Problem {
    Problem { code, text }
}
