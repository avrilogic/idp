//! The internal address: idp ends TLS there itself, under a certificate of its
//! own CA (docu/operations.md, "Where it runs"). Services trust this CA and no
//! other, so neither the reverse proxy nor the LAN's CA can take idp's place
//! (T30).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use axum::Router;
use idp_core::kernel::{Duration, Result, TenantId, Time, Uuid};
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::version::TLS13;
use tokio::net::TcpListener;

use crate::db::Db;
use crate::now;
use crate::seal::{Keys, Place};
use crate::sites::Sites;

pub const CA_KEY: Place = Place {
    tenant: TenantId(Uuid::nil()),
    what: "installation.ca_key",
    row: Uuid::nil(),
};

/// Changed by command, with the old and the new one side by side in the
/// services; never by itself.
const CA_LENGTH: Duration = Duration::days(20 * 365);
const LENGTH: Duration = Duration::days(90);
/// A certificate is replaced so long before its end.
const EARLY: Duration = Duration::days(30);
/// Clocks that are behind.
const SKEW: Duration = Duration::HOUR;

/// Marks a request that came in by the internal address.
#[derive(Clone, Copy)]
pub struct Inside;

/// What the CA says about itself. Always the same: together with the key it is
/// all that signing needs.
fn authority(now: Time) -> CertificateParams {
    let mut p = CertificateParams::default();
    p.distinguished_name
        .push(DnType::CommonName, "idp internal CA");
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    (p.not_before, p.not_after) = (now - SKEW, now + CA_LENGTH);
    p
}

/// The certificate and the key of the CA, as PEM. Makes them if there are none.
async fn ca(db: &Db, keys: &Keys) -> Result<(String, KeyPair)> {
    let read = || {
        sqlx::query_as::<_, (String, Vec<u8>)>(
            "SELECT ca_cert, ca_key FROM installation WHERE ca_cert IS NOT NULL",
        )
    };
    let found = match read().fetch_optional(db.no_tenant()).await? {
        Some(found) => found,
        None => {
            let new = CertifiedIssuer::self_signed(authority(now()), KeyPair::generate()?)?;
            let key = keys.seal(CA_KEY, new.key().serialize_pem().as_bytes())?;
            // Of two who make one, the first wins.
            sqlx::query("UPDATE installation SET ca_cert = $1, ca_key = $2 WHERE ca_cert IS NULL")
                .bind(new.pem())
                .bind(key)
                .execute(db.no_tenant())
                .await?;
            read().fetch_one(db.no_tenant()).await?
        }
    };
    let key = String::from_utf8(keys.open(CA_KEY, &found.1)?)?;
    Ok((found.0, KeyPair::from_pem(&key)?))
}

/// The certificate that services get by hand.
pub async fn ca_certificate(db: &Db, keys: &Keys) -> Result<String> {
    Ok(ca(db, keys).await?.0)
}

#[derive(Debug)]
struct Certificate {
    key: Arc<CertifiedKey>,
    ends_at: Time,
}

/// The certificates of the internal names. They live in memory only: every
/// start makes new ones.
#[derive(Debug)]
struct Certificates(RwLock<HashMap<String, Certificate>>);

impl ResolvesServerCert for Certificates {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let all = self.0.read().unwrap_or_else(|e| e.into_inner());
        // Another name gets no answer at all.
        all.get(hello.server_name()?).map(|c| c.key.clone())
    }
}

#[derive(Clone)]
pub struct Server {
    db: Db,
    keys: Arc<Keys>,
    sites: Sites,
    provider: Arc<CryptoProvider>,
    certificates: Arc<Certificates>,
}

impl Server {
    pub fn new(db: Db, keys: Keys, sites: Sites) -> Server {
        Server {
            db,
            keys: Arc::new(keys),
            sites,
            provider: Arc::new(aws_lc_rs::default_provider()),
            certificates: Arc::new(Certificates(RwLock::default())),
        }
    }

    /// Makes the certificates that are missing or end soon.
    pub async fn renew(&self) -> Result<()> {
        let mut names = vec![];
        for t in self.sites.tenants.all().await? {
            let host = self.sites.tenants.by_id(t).await?.internal_host;
            // A certificate knows no ports.
            names.extend(host.map(|h| h.split(':').next().unwrap_or_default().to_owned()));
        }
        let now = now();
        {
            let mut all = self.write();
            all.retain(|name, c| names.contains(name) && c.ends_at - EARLY > now);
            names.retain(|name| !all.contains_key(name));
        }
        if names.is_empty() {
            return Ok(());
        }
        let (_, key) = ca(&self.db, &self.keys).await?;
        let issuer = Issuer::new(authority(now), key);
        for name in names {
            let made = self.make(&name, now, &issuer)?;
            tracing::info!(name, "made a certificate for the internal address");
            self.write().insert(name, made);
        }
        Ok(())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<String, Certificate>> {
        self.certificates
            .0
            .write()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn make(&self, name: &str, now: Time, issuer: &Issuer<'_, KeyPair>) -> Result<Certificate> {
        let mut p = CertificateParams::new([name.to_owned()])?;
        p.distinguished_name.push(DnType::CommonName, name);
        p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        p.use_authority_key_identifier_extension = true;
        let ends_at = now + LENGTH;
        (p.not_before, p.not_after) = (now - SKEW, ends_at);
        let key = KeyPair::generate()?;
        let certificate = p.signed_by(&key, issuer)?;
        let key = PrivatePkcs8KeyDer::from(key.serialize_der()).into();
        let key = self.provider.key_provider.load_private_key(key)?;
        Ok(Certificate {
            key: Arc::new(CertifiedKey::new(vec![certificate.der().clone()], key)),
            ends_at,
        })
    }

    /// Serves what programs ask for, and nothing else, until `stop`.
    pub async fn serve(
        &self,
        listener: TcpListener,
        router: Router,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> Result<()> {
        let tls = rustls::ServerConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&TLS13])?
            .with_no_client_auth();
        let mut tls = tls.with_cert_resolver(self.certificates.clone());
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        connectrpc::axum::serve_tls(listener, router, Arc::new(tls))
            .with_connection_extensions(|_, all| {
                all.insert(Inside);
            })
            .with_graceful_shutdown(stop)
            .await?;
        Ok(())
    }

    /// Makes the certificates and begins to listen.
    pub async fn listen(&self, addr: &str) -> Result<(TcpListener, SocketAddr)> {
        self.renew().await?;
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        Ok((listener, addr))
    }
}

#[cfg(test)]
mod tests {
    use idp_core::kernel::Origin;
    use reqwest::Certificate;

    use super::*;
    use crate::config::Config;
    use crate::db::testdb;
    use crate::{Parts, webui};

    const APP: webui::Files = |_| Some((b"the app"[..].into(), "text/html".into()));

    /// FR-077: who trusts this CA alone reaches idp; who does not, does not.
    #[tokio::test]
    async fn its_own_ca_and_no_other() {
        testdb::with(async |db| {
            let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "x".into()));
            let (cfg, line) = (cfg.unwrap(), Keys::new_line());
            let keys = || Keys::parse(&line).unwrap();
            db.check_key(&keys()).await.unwrap();
            let parts = Parts::new(&cfg, db.clone(), keys()).await.unwrap();

            let server = Server::new(db.clone(), keys(), parts.sites.clone());
            let (listener, addr) = server.listen("127.0.0.1:0").await.unwrap();
            // The names are known only now, with the port.
            let (public, internal) = (
                format!("id.test:{}", addr.port()),
                format!("id.internal:{}", addr.port()),
            );
            let tenants = &parts.sites.tenants;
            let me = Origin::command();
            let made = tenants.create(&me, &public, Some(&internal), "T");
            made.await.unwrap();
            server.renew().await.unwrap();
            let router = parts.router(&cfg, Some(APP));
            let serving = tokio::spawn({
                let server = server.clone();
                async move { server.serve(listener, router, std::future::pending()).await }
            });

            let ca = ca_certificate(&db, &keys()).await.unwrap();
            assert_eq!(ca, ca_certificate(&db, &keys()).await.unwrap(), "one CA");
            let client = |all: &[&str]| {
                let all = all
                    .iter()
                    .map(|c| Certificate::from_pem(c.as_bytes()).unwrap());
                let mut b = reqwest::Client::builder().tls_certs_only(all);
                for name in ["id.test", "id.internal"] {
                    b = b.resolve(name, addr);
                }
                b.build().unwrap()
            };
            let ours = client(&[&ca]);
            let ask = |host: &str, path: &str| ours.get(format!("https://{host}{path}")).send();
            let keys = ask(&internal, "/oauth/keys").await.unwrap();
            assert_eq!(keys.status(), 200);
            assert_eq!(ask(&internal, "/signin").await.unwrap().status(), 404);
            assert!(ask(&public, "/signin").await.is_err(), "no certificate");
            // Asked for with the right name, but meant for the public one.
            let odd = ours.get(format!("https://{internal}/oauth/authorize"));
            let odd = odd.header("host", &public).send().await.unwrap();
            assert_eq!(odd.status(), 404);

            // The LAN's CA, with the same name and all.
            let other =
                CertifiedIssuer::self_signed(authority(now()), KeyPair::generate().unwrap());
            let theirs = client(&[&other.unwrap().pem()]);
            let refused = theirs.get(format!("https://{internal}/oauth/keys")).send();
            assert!(refused.await.is_err());
            serving.abort();
        })
        .await;
    }
}
