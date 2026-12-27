//! Calls the programs that want to hear of a sign-out (Back-Channel Logout
//! 1.0, section 2.5).

use std::time::Duration;

use idp_core::kernel::{Result, async_trait};
use idp_core::provider::Messenger;

const PATIENCE: Duration = Duration::from_secs(5);

pub struct Caller(reqwest::Client);

impl Caller {
    pub fn new() -> Result<Caller> {
        let http = reqwest::Client::builder()
            .user_agent("idp")
            .timeout(PATIENCE)
            .no_proxy()
            // An administrator allowed this address and no other (T26).
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Caller(http))
    }
}

#[async_trait]
impl Messenger for Caller {
    async fn sign_out(&self, address: &str, token: &str) -> Result<()> {
        let call = self.0.post(address).form(&[("logout_token", token)]);
        // What it answers beyond that is nobody's business and is not read.
        let status = call.send().await?.status();
        if !status.is_success() {
            return Err(std::io::Error::other(format!("it says {status}")).into());
        }
        Ok(())
    }
}
