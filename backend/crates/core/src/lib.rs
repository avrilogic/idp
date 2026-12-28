//! The core: one module per area, each with its rules, its use cases and its
//! ports. It knows the standard library, the kernel and the evaluator that
//! programs use as well (`idp_rights`); SQL, HTTP and
//! protobuf live in the server crate, which this crate cannot see.

pub mod account;
pub mod agent;
pub mod audit;
pub mod instance;
pub mod kernel;
pub mod keys;
pub mod mail;
pub mod notification;
pub mod outpost;
pub mod permission;
pub mod provider;
pub mod report;
pub mod stream;
pub mod tenant;
pub mod upstream;
