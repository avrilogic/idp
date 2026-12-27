//! Fetches what an app says about itself. Anybody chooses the address, so idp
//! goes to public ones only, and to no other from there (T48).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use idp_core::agent::{Document, Documents};
use idp_core::kernel::{Kind, Result, async_trait, refusal};
use reqwest::redirect::Policy;
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use tokio::sync::Semaphore;

/// For its turn, for finding the name and for the answer together.
const PATIENCE: Duration = Duration::from_secs(5);
/// Bytes of a document at most.
const MAX: usize = 5 << 10;
/// So many are fetched at once, however many people somebody sends here.
const AT_ONCE: usize = 8;

pub struct Fetcher {
    /// In development: also without TLS, and from this computer.
    plain_http: bool,
    turns: Semaphore,
}

#[derive(Deserialize)]
struct Read {
    client_id: String,
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}

#[async_trait]
impl Documents for Fetcher {
    async fn fetch(&self, address: &str) -> Result<Document> {
        let fetched = async {
            let _turn = self.turns.acquire().await.map_err(|e| e.to_string())?;
            self.get(address).await
        };
        let fetched = tokio::time::timeout(PATIENCE, fetched).await;
        let fetched = fetched.unwrap_or_else(|_| Err("it takes too long".to_owned()));
        let read = fetched.map_err(|why| {
            tracing::info!(address, why, "the document of an app was not read");
            let text =
                "the app that sent you here cannot be checked: its document cannot be fetched";
            refusal(Kind::Precondition, text)
        })?;
        Ok(Document {
            client_id: read.client_id,
            name: read.client_name,
            redirects: read.redirect_uris,
            auth_method: read.token_endpoint_auth_method,
        })
    }
}

impl Fetcher {
    pub fn new(plain_http: bool) -> Fetcher {
        Fetcher {
            plain_http,
            turns: Semaphore::new(AT_ONCE),
        }
    }

    async fn get(&self, address: &str) -> std::result::Result<Read, String> {
        let url = Url::parse(address).map_err(|e| e.to_string())?;
        let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
            return Err("it has no host".into());
        };
        // An IPv6 address stands in brackets there.
        let name = host.trim_start_matches('[').trim_end_matches(']');
        let found = tokio::net::lookup_host((name, port)).await;
        let found: Vec<SocketAddr> = found.map_err(|e| e.to_string())?.collect();
        // One that is not public is enough: honest ones have none.
        if !self.plain_http && !found.iter().all(|a| is_public(a.ip())) {
            return Err("it is no public address".into());
        }
        // Bound to what was just looked at: the name may say something else a
        // moment later.
        let http = reqwest::Client::builder()
            .user_agent("idp")
            .https_only(!self.plain_http)
            .no_proxy()
            .redirect(Policy::none())
            .resolve_to_addrs(host, &found)
            .build();
        let get = http.map_err(|e| e.to_string())?.get(url);
        let mut res = get.send().await.map_err(|e| e.to_string())?;
        if res.status() != StatusCode::OK {
            return Err(format!("the answer is {}", res.status()));
        }
        let mut body = vec![];
        while let Some(part) = res.chunk().await.map_err(|e| e.to_string())? {
            body.extend_from_slice(&part);
            if body.len() > MAX {
                return Err("it is too long".into());
            }
        }
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }
}

/// Whether an address belongs to the internet, and to nobody's own network or
/// computer.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let special = ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || matches!(
            (a, b, c),
            (0, ..) | (100, 64..=127, _) | (192, 0, 0) | (198, 18 | 19, _) | (224.., ..)
        );
    !special
}

/// Only what is given out to networks (2000::/3): so loopback, link-local, own
/// networks and IPv4 in other clothes are out. Of that not Teredo and its
/// neighbours, 6to4, and the addresses for examples.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    let special = matches!(
        (a, b),
        (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
    );
    a & 0xe000 == 0x2000 && !special
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_addresses() {
        for (ip, public) in [
            ("93.184.215.14", true),
            ("100.63.255.255", true),
            ("0.0.0.0", false),
            ("10.1.1.1", false),
            ("100.64.0.1", false),
            ("127.0.0.1", false),
            ("169.254.169.254", false),
            ("172.16.0.1", false),
            ("192.0.0.8", false),
            ("192.0.2.1", false),
            ("192.168.1.1", false),
            ("198.18.0.1", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
            ("2606:2800:21f:cb07:6820:80da:af6b:8b2c", true),
            ("2001:4860:4860::8888", true),
            ("::", false),
            ("::1", false),
            ("::ffff:10.1.1.1", false),
            ("::ffff:93.184.215.14", false),
            ("64:ff9b::a01:101", false),
            ("2001::a01:101", false),
            ("2001:db8::1", false),
            ("2002:a01:101::1", false),
            ("fc00::1", false),
            ("fd12:3456::1", false),
            ("fe80::1", false),
            ("ff02::1", false),
        ] {
            assert_eq!(is_public(ip.parse().unwrap()), public, "{ip}");
        }
    }

    /// T48: also where the name only leads to such an address.
    #[tokio::test]
    async fn never_goes_inside() {
        let fetcher = Fetcher::new(false);
        for address in [
            "https://localhost/client.json",
            "https://127.0.0.1/client.json",
            "https://[::1]/client.json",
        ] {
            let why = fetcher.get(address).await.err().unwrap();
            assert_eq!(why, "it is no public address", "{address}");
        }
    }

    /// T48: slow ones do not pile up.
    #[tokio::test]
    async fn only_some_at_once() {
        let slow = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/client.json", slow.local_addr().unwrap());
        let fetcher = Fetcher::new(true);
        let all = futures_util::future::join_all((0..20).map(|_| fetcher.fetch(&address)));
        // They are let in and never get an answer.
        let mut held = vec![];
        let count = async {
            loop {
                held.push(slow.accept().await.unwrap());
            }
        };
        let both = futures_util::future::join(all, count);
        let done = tokio::time::timeout(Duration::from_secs(2), both).await;
        assert!(done.is_err() && held.len() == AT_ONCE, "{}", held.len());
    }
}
