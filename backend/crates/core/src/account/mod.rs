//! People: their accounts, how they prove who they are, and the browsers they
//! are signed in with (docu/accounts.md).
//!
//! [`Account`] is the aggregate. Signing in lives here too, not in a module of
//! its own: both need the same passwords, limits and sessions, and modules do
//! not know each other.

mod act;
mod addresses;
mod admin;
mod attempt;
mod emergency;
mod factor;
mod factors;
mod join;
mod limits;
mod mailbox;
mod model;
mod password;
mod people;
mod ports;
mod profile;
mod recovery;
mod session;
mod signin;
mod typed;
mod upstream;

pub use act::Allowed;
pub use admin::{Group, Listed};
pub use attempt::{ATTEMPT_LENGTH, Act, Attempt, Challenge, First};
pub use emergency::EMERGENCY_LENGTH;
pub use factor::{App, Link, Method, PROOF_LENGTH, Passkey, RECOVERY_CODES, Strength};
pub use join::{INVITATION_LENGTH, Invitation, Joined, Newcomer, With};
pub use limits::{Guess, HERE_WINDOW, IN_A_ROW, NETWORK_WINDOW, PROGRAM_WINDOW, Tally};
pub use mailbox::{Asked, CODE_LENGTH, LINK_LENGTH, MAIL_WINDOW, Mailed, Purpose, Secret};
pub use model::{
    Account, Data, Email, Ends, FirstKey, LEAVING_LENGTH, OLD_ADDRESS_LENGTH, RESET_DELAY, Reader,
    State,
};
pub use password::{MAX_PASSWORD, MIN_PASSWORD};
pub use people::{Parts, Service};
pub use ports::{
    Codes, Duties, Finish, Found, Late, Letter, NewApp, News, OnMachine, Passkeys, Post, Secrets,
    Site, Store, Upstreams, Vouched,
};
pub use profile::MAX_PHOTO;
pub use recovery::WayBack;
pub use session::{SESSION_LENGTH, SESSION_UNUSED, Session};
pub use signin::{Client, Entered, SignedIn};
pub use typed::{Moving, Offered, Place};
pub use upstream::{Arrived, Stranger};
