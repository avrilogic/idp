//! Both ends know one certificate of the other, exchanged by hand. No CA, no
//! names: whoever has another key is refused before a byte is read (T54).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use idp_core::instance::Number;
use idp_core::kernel::{Kind, Result, refusal};
use rcgen::{CertificateParams, DnType, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::version::TLS13;
use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, Error, SignatureScheme};

/// The name in every certificate. PostgreSQL finds the user by it.
const NAME: &str = "copy";

/// Makes a key and its certificate, one below the other.
pub fn new_key() -> Result<String> {
    let key = KeyPair::generate()?;
    let mut p = CertificateParams::new([format!("{NAME}.idp.internal")])?;
    p.distinguished_name.push(DnType::CommonName, NAME);
    let certificate = p.self_signed(&key)?;
    Ok(format!("{}{}", key.serialize_pem(), certificate.pem()))
}

fn read(file: &str) -> Result<Vec<u8>> {
    std::fs::read(file).map_err(|e| refusal(Kind::Invalid, format!("read {file}: {e}")))
}

pub fn certificate(file: &str) -> Result<CertificateDer<'static>> {
    CertificateDer::from_pem_slice(&read(file)?).map_err(|_| {
        let text = format!("there is no certificate in {file} (idp instance new-key makes one)");
        refusal(Kind::Invalid, text)
    })
}

/// The certificate of a key file, for the other machine.
pub fn certificate_pem(file: &str) -> Result<String> {
    certificate(file)?;
    let text = String::from_utf8(read(file)?)?;
    let at = text.find("-----BEGIN CERTIFICATE-----");
    Ok(at.map(|at| text[at..].to_owned()).unwrap_or_default())
}

/// Who somebody is that has proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The same key: a command on this machine.
    Me,
    Other,
    Instance(Number),
}

/// Knows some certificates and refuses all others.
#[derive(Debug)]
pub struct Known {
    all: Vec<(Who, CertificateDer<'static>)>,
    provider: Arc<CryptoProvider>,
    /// When somebody came with another one the last time.
    stranger: Mutex<Option<Instant>>,
}

impl Known {
    pub fn new(all: Vec<(Who, CertificateDer<'static>)>) -> Arc<Known> {
        Arc::new(Known {
            all,
            provider: Arc::new(aws_lc_rs::default_provider()),
            stranger: Mutex::default(),
        })
    }

    pub fn who(&self, certificate: &CertificateDer<'_>) -> Option<Who> {
        let found = self.all.iter().find(|(_, one)| one == certificate);
        found.map(|(who, _)| *who)
    }

    /// How long ago somebody came with another one.
    pub fn stranger(&self) -> Option<Duration> {
        let last = self.stranger.lock().unwrap_or_else(|e| e.into_inner());
        last.map(|at| at.elapsed())
    }

    fn check(&self, certificate: &CertificateDer<'_>) -> std::result::Result<(), Error> {
        if self.who(certificate).is_some() {
            return Ok(());
        }
        *self.stranger.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        tracing::warn!("somebody with an unknown key wanted to be the other instance");
        Err(CertificateError::UnknownIssuer.into())
    }

    fn signed(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        let known = &self.provider.signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, certificate, signature, known)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        let known = &self.provider.signature_verification_algorithms;
        known.supported_schemes()
    }

    fn own(file: &str) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        let key = PrivateKeyDer::from_pem_slice(&read(file)?).map_err(|_| {
            let text = format!("there is no key in {file} (idp instance new-key makes one)");
            refusal(Kind::Invalid, text)
        })?;
        Ok((vec![certificate(file)?], key))
    }

    pub fn server(self: &Arc<Self>, key_file: &str) -> Result<rustls::ServerConfig> {
        let (certificates, key) = Known::own(key_file)?;
        let c = rustls::ServerConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&TLS13])?
            .with_client_cert_verifier(self.clone())
            .with_single_cert(certificates, key)?;
        Ok(c)
    }

    pub fn client(self: &Arc<Self>, key_file: &str) -> Result<rustls::ClientConfig> {
        let (certificates, key) = Known::own(key_file)?;
        let c = rustls::ClientConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(self.clone())
            .with_client_auth_cert(certificates, key)?;
        Ok(c)
    }
}

impl ServerCertVerifier for Known {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        self.check(certificate)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        Err(Error::General("only TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        self.signed(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ClientCertVerifier for Known {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> std::result::Result<ClientCertVerified, Error> {
        self.check(certificate)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        Err(Error::General("only TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        self.signed(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}
