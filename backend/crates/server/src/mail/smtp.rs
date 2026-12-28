//! Sends mails over SMTP with STARTTLS.

use idp_core::kernel::{Kind, Result, Uuid, async_trait, refusal};
use idp_core::mail::{Mail, Mailer};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

/// The mail server.
pub struct Settings {
    /// Host with port, e.g. "mx.example.org:587".
    pub host: String,
    pub user: String,
    pub password: String,
    /// The sender, e.g. "Idp <no-reply@example.org>".
    pub from: String,
    /// Allows a server without encryption; only for development and tests.
    pub plain: bool,
}

/// So long somebody who waits for a page waits for the mail server.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

/// So long the whole of sending may take; the rest of a turn
/// (`idp_core::mail::TURN`) is for writing it down.
const SENDING: std::time::Duration = std::time::Duration::from_secs(40);

/// Implements the core's `Mailer`.
pub struct Sender {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl Sender {
    /// Checks the settings.
    pub fn new(s: &Settings) -> Result<Sender> {
        let from: Mailbox = s
            .from
            .parse()
            .map_err(|e| refusal(Kind::Invalid, format!("IDP_MAIL_FROM: {e}")))?;
        let (host, port) = s
            .host
            .rsplit_once(':')
            .and_then(|(h, p)| Some((h, p.parse::<u16>().ok()?)))
            .ok_or_else(|| refusal(Kind::Invalid, "IDP_SMTP_HOST needs host:port"))?;
        let builder = if s.plain {
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?
        };
        let mut builder = builder
            .port(port)
            .timeout(Some(std::time::Duration::from_secs(20)));
        if !s.user.is_empty() {
            builder = builder.credentials(Credentials::new(s.user.clone(), s.password.clone()));
        }
        Ok(Sender {
            transport: builder.build(),
            from,
        })
    }
}

#[async_trait]
impl Mailer for Sender {
    async fn ready(&self) -> Result<()> {
        let there = tokio::time::timeout(PATIENCE, self.transport.test_connection()).await;
        if let Ok(Ok(true)) = there {
            return Ok(());
        }
        Err(refusal(
            Kind::Precondition,
            "no mail can be sent at the moment, the mail server does not answer; try again later",
        ))
    }

    async fn send(&self, id: Uuid, m: &Mail) -> Result<()> {
        let to: Mailbox =
            m.to.parse()
                .map_err(|_| refusal(Kind::Invalid, "enter a valid e-mail address"))?;
        let letter = m.letter.clone();
        let message = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(letter.subject)
            // Sent once more after a crash, it is still the same mail.
            .message_id(Some(format!("<{id}@{}>", self.from.email.domain())))
            .multipart(MultiPart::alternative_plain_html(letter.text, letter.html))?;
        let sent = tokio::time::timeout(SENDING, self.transport.send(message)).await;
        sent.map_err(|_| refusal(Kind::Precondition, "the mail server took too long"))??;
        Ok(())
    }
}
