//! Outposts: what idp keeps of them (`pg`, `rpc`), and the outpost itself, which
//! is this program in another role (`run`).

pub mod pg;
pub mod rpc;

mod assertion;
mod door;
mod guarded;
mod guide;
mod pages;
pub mod run;
mod signin;
mod state;
#[cfg(test)]
mod tests;
