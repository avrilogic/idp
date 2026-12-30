//! The service: adapters around the core, the Connect API and the web app.
//! [`Parts`] is the only place that knows every module and its adapters.

// Handlers implement the generated traits with plain `async fn`, which
// refines the trait's `impl Future` return type. That is intended.
#![allow(refining_impl_trait)]

pub mod access;
pub mod account;
pub mod agent;
pub mod agents;
pub mod audit;
pub mod authzen;
pub mod backup;
pub mod bell;
pub mod channel;
pub mod codes;
pub mod config;
pub mod db;
pub mod events;
pub mod health;
pub mod inside;
pub mod instance;
pub mod keys;
pub mod letters;
pub mod logouts;
pub mod mail;
pub mod moves;
pub mod news;
pub mod notification;
pub mod outpost;
pub mod outposts;
pub mod pairing;
pub mod paper;
pub mod passkey;
pub mod people;
pub mod permission;
pub mod provider;
pub mod report;
pub mod reseal;
pub mod restore;
pub mod rights;
pub mod rpcx;
pub mod seal;
pub mod secrets;
pub mod sign;
pub mod sites;
pub mod stream;
pub mod tenant;
pub mod typed;
pub mod upstream;
pub mod upstreams;
pub mod webui;

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use connectrpc::PeerAddr;
use connectrpc::{ConnectRpcService, Limits};
use idp_api::v1::{
    AddressServiceExt, AgentServiceExt, ChannelServiceExt, DeletionServiceExt, FactorServiceExt,
    HealthServiceExt, JoinServiceExt, LogServiceExt, MailServiceExt, MeServiceExt, MoveServiceExt,
    NotificationServiceExt, OutpostServiceExt, PairingServiceExt, PeopleServiceExt,
    ProgramServiceExt, RecoveryServiceExt, ReportServiceExt, RightsServiceExt, SettingsServiceExt,
    SignInServiceExt, UpstreamServiceExt, VisitServiceExt,
};
use idp_core::account::{Method as Way, News, Session, Strength};
use idp_core::kernel::{Duration as Span, Origin, Result, TenantId, Time, Uuid};
use idp_core::mail::Mailer;
use idp_core::provider::{Login, Site, Visitor};
use idp_core::tenant::Side;

use crate::backup::Backups;
use crate::bell::Bell;
use crate::channel::{Channels, Hub};
use crate::config::Config;
use crate::db::Db;
use crate::health::Health;
use crate::inside::Inside;
use crate::instance::Instance;
use crate::letters::Letters;
use crate::logouts::Logouts;
use crate::pairing::Lines;
use crate::seal::Keys;
use crate::sites::Sites;

const SERVICES: [&str; 22] = [
    "HealthService",
    "SignInService",
    "JoinService",
    "RecoveryService",
    "MeService",
    "VisitService",
    "MoveService",
    "FactorService",
    "AddressService",
    "PeopleService",
    "ProgramService",
    "PairingService",
    "SettingsService",
    "UpstreamService",
    "MailService",
    "LogService",
    "RightsService",
    "OutpostService",
    "AgentService",
    "ReportService",
    "NotificationService",
    "DeletionService",
];

/// Given by whoever builds the image.
pub const VERSION: &str = match option_env!("VERSION") {
    Some(v) => v,
    None => "dev",
};

/// Bytes of one API request at most.
const MAX_REQUEST: usize = 1 << 20;

/// The modules with their adapters. The command line uses them without the
/// router.
#[derive(Clone)]
pub struct Parts {
    pub db: Db,
    pub sites: Sites,
    pub accounts: Arc<idp_core::account::Service>,
    pub keys: Arc<idp_core::keys::Service>,
    pub provider: Arc<idp_core::provider::Service>,
    pub letters: Letters,
    pub lines: Lines,
    pub upstreams: Arc<idp_core::upstream::Service>,
    pub rights: Arc<idp_core::permission::Service>,
    /// Rings when rights change, and when there is something in a stream.
    pub bells: [Bell; 2],
    /// Programs that can be asked.
    pub hub: Hub,
    pub streams: Arc<idp_core::stream::Service>,
    pub agents: Arc<idp_core::agent::Service>,
    pub epoch: i64,
    pub outposts: Arc<idp_core::outpost::Service>,
    pub log: Arc<idp_core::audit::Service>,
    pub reports: Arc<idp_core::report::Service>,
    pub backups: Option<Arc<Backups>>,
    pub health: Arc<Health>,
}

/// Cut to microseconds, the precision PostgreSQL stores.
pub fn now() -> Time {
    let t = Time::now_utc();
    t - Span::nanoseconds(i64::from(t.nanosecond() % 1000))
}

/// Where the backups go, if there are any.
pub fn backups(cfg: &Config, db: &Db) -> Result<Option<Backups>> {
    let made = cfg.backup.as_ref();
    made.map(|(dir, key)| Backups::new(db.clone(), dir, key))
        .transpose()
}

impl Parts {
    /// Opens the database and checks that the sealing key belongs to it.
    pub async fn open(cfg: &Config) -> Result<Parts> {
        let db = db::connect_only(&cfg.database_url).await?;
        instance::may_write(&db, cfg.two.as_ref()).await?;
        Parts::open_at(cfg, db, None).await
    }

    /// The same for an instance that has found out that it may write.
    pub async fn open_as(cfg: &Config, two: Arc<Instance>) -> Result<Parts> {
        let db = db::connect_only(&cfg.database_url).await?;
        Parts::open_at(cfg, db, Some(two)).await
    }

    async fn open_at(cfg: &Config, db: Db, two: Option<Arc<Instance>>) -> Result<Parts> {
        let keys = Keys::load(&cfg.sealing_key_file)?;
        if let (true, Some(backups)) = (db.is_behind().await?, backups(cfg, &db)?) {
            // Before a new version changes the tables.
            backups.dump(now()).await?;
        }
        db.migrate().await?;
        db.check_key(&keys).await?;
        reseal::check(&db, &keys).await?;
        Parts::with(cfg, db, keys, two).await
    }

    #[cfg(test)]
    async fn new(cfg: &Config, db: Db, keys: Keys) -> Result<Parts> {
        Parts::with(cfg, db, keys, None).await
    }

    async fn with(cfg: &Config, db: Db, keys: Keys, two: Option<Arc<Instance>>) -> Result<Parts> {
        let sealing = Arc::new(keys);
        let mailer: Option<Arc<dyn Mailer>> = if cfg.smtp_host.is_empty() {
            None
        } else {
            Some(Arc::new(mail::smtp::Sender::new(&mail::smtp::Settings {
                host: cfg.smtp_host.clone(),
                user: cfg.smtp_user.clone(),
                password: cfg.smtp_password.clone(),
                from: cfg.mail_from.clone(),
                plain: cfg.smtp_plain,
            })?))
        };
        let sites = Sites {
            tenants: Arc::new(idp_core::tenant::Service {
                store: Arc::new(tenant::pg::Store(db.clone())),
                now,
                new_id: Uuid::now_v7,
            }),
            plain_http: cfg.plain_http,
            open: Arc::new(AtomicBool::new(restore::is_open(&db).await?)),
        };
        let mails = Arc::new(idp_core::mail::Service {
            store: Arc::new(mail::pg::Store {
                db: db.clone(),
                keys: sealing.clone(),
            }),
            mailer,
            hash: secrets::digest,
            now,
            new_id: Uuid::now_v7,
        });
        let wishes = Arc::new(agents::Wishes::default());
        let letters = Letters {
            mails,
            notifications: Arc::new(idp_core::notification::Service {
                store: Arc::new(notification::pg::Store(db.clone())),
                waits: wishes.clone(),
                hash: secrets::digest,
                now,
                new_id: Uuid::now_v7,
            }),
            sites: sites.clone(),
            sending: Arc::default(),
        };
        let known = cfg.upstreams.iter().cloned();
        let upstreams = Arc::new(idp_core::upstream::Service {
            known: known
                .map(|(name, issuer)| idp_core::upstream::Known { name, issuer })
                .collect(),
            store: Arc::new(upstream::pg::Store {
                db: db.clone(),
                keys: sealing.clone(),
            }),
            client: Arc::new(upstream::oidc::Client::new(cfg.plain_http)?),
            new_token: secrets::token,
            now,
            new_id: Uuid::now_v7,
        });
        let secrets = Arc::new(secrets::Argon::default());
        let rights = Arc::new(idp_core::permission::Service {
            store: Arc::new(permission::pg::Store(db.clone())),
            hash: secrets::digest,
            now,
            new_id: Uuid::now_v7,
        });
        let streams = Arc::new(idp_core::stream::Service {
            store: Arc::new(stream::pg::Store(db.clone())),
            now,
            new_id: Uuid::now_v7,
        });
        let accounts = idp_core::account::Service::new(idp_core::account::Parts {
            store: Arc::new(account::pg::Store {
                db: db.clone(),
                keys: sealing.clone(),
            }),
            secrets: secrets.clone(),
            passkeys: Arc::new(passkey::Checker),
            upstreams: Arc::new(upstreams::Upstreams(upstreams.clone())),
            codes: Arc::new(codes::Apps),
            post: Arc::new(letters.clone()),
            duties: Arc::new(people::Duties {
                rights: rights.clone(),
                streams: streams.clone(),
                now,
            }),
            now,
            new_id: Uuid::now_v7,
        });
        let accounts = Arc::new(accounts.await?);
        let keys = Arc::new(idp_core::keys::Service {
            store: Arc::new(keys::pg::Store {
                db: db.clone(),
                keys: sealing.clone(),
            }),
            maker: Arc::new(sign::Generator),
            now,
            new_id: Uuid::now_v7,
        });
        let inbox: Option<Arc<dyn idp_core::report::Inbox>> = match &cfg.postgate {
            Some((url, key)) => Some(Arc::new(report::postgate::Client::new(url, key)?)),
            None => None,
        };
        let backups = backups(cfg, &db)?.map(Arc::new);
        let epoch = sqlx::query_scalar("SELECT epoch FROM installation")
            .fetch_optional(db.no_tenant())
            .await?
            .unwrap_or_default();
        let provider = Arc::new(idp_core::provider::Service {
            store: Arc::new(provider::pg::Store(db.clone(), sealing.clone())),
            people: Arc::new(people::People(accounts.clone())),
            secrets: secrets.clone(),
            signer: Arc::new(sign::Signer(keys.clone())),
            messenger: Arc::new(provider::backchannel::Caller::new()?),
            now,
            new_id: Uuid::now_v7,
        });
        let agents = Arc::new(idp_core::agent::Service {
            store: Arc::new(agent::pg::Store(db.clone())),
            programs: Arc::new(agents::Places {
                rights: rights.clone(),
                provider: provider.clone(),
                now,
            }),
            documents: Arc::new(agent::document::Fetcher::new(cfg.plain_http)),
            secrets: secrets.clone(),
            post: Arc::new(agents::Owners(accounts.clone())),
            plain_http: cfg.plain_http,
            now,
            new_id: Uuid::now_v7,
        });
        wishes.0.get_or_init(|| agents.clone());
        Ok(Parts {
            agents,
            health: Arc::new(Health {
                db: db.clone(),
                sites: sites.clone(),
                backups: backups.clone(),
                secrets,
                mail: !cfg.smtp_host.is_empty(),
                two,
                told: Mutex::default(),
            }),
            lines: Lines {
                db: db.clone(),
                keys: sealing.clone(),
                sites: sites.clone(),
            },
            sites,
            outposts: Arc::new(idp_core::outpost::Service {
                store: Arc::new(outpost::pg::Store(db.clone())),
                programs: Arc::new(outposts::Programs(provider.clone())),
                new_token: secrets::token,
                hash: secrets::digest,
                epoch,
                now,
                new_id: Uuid::now_v7,
            }),
            provider,
            rights,
            bells: ["rights", "events"].map(Bell::new),
            hub: Hub::default(),
            streams,
            epoch,
            log: Arc::new(idp_core::audit::Service {
                store: Arc::new(audit::pg::Store(db.clone())),
            }),
            reports: Arc::new(idp_core::report::Service {
                inbox,
                store: Arc::new(report::pg::Store(db.clone())),
                post: (!cfg.smtp_host.is_empty())
                    .then(|| Arc::new(people::Reporters(accounts.clone())) as Arc<_>),
                now,
                lately: Mutex::default(),
            }),
            backups,
            accounts,
            keys,
            letters,
            upstreams,
            db,
        })
    }

    /// What runs once a minute: drops what is over, does what is due, sends the
    /// mails that wait, changes the signing keys, seals the audit log. If something fails, the rest goes on.
    pub async fn every_minute(&self) {
        let tenants = self.sites.tenants.all().await;
        let tenants = tenants.unwrap_or_else(|e| {
            tracing::error!(error = %e, "the jobs of the minute found no tenants");
            vec![]
        });
        for t in tenants {
            if let Err(e) = self.accounts.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "tidying up failed");
            }
            if let Err(e) = self.send_the_day(t).await {
                tracing::error!(error = %e, tenant = %t.0, "the daily mails were not written");
            }
            if let Err(e) = self.letters.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "tidying up after news failed");
            }
            self.letters.deliver(t).await;
            // By itself: a program that is away does not hold up the rest.
            let logouts = self.logouts();
            tokio::spawn(async move { logouts.deliver(t).await });
            if let Err(e) = self.provider.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "tidying up after programs failed");
            }
            if let Err(e) = self.streams.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "tidying up after streams failed");
            }
            if let Err(e) = self.agents.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "tidying up after keys failed");
            }
            if let Err(e) = self.rights.tidy(t).await {
                tracing::error!(error = %e, tenant = %t.0, "ending what a role had let in failed");
            }
            if let Err(e) = self.keys.turn(t).await {
                tracing::error!(error = %e, tenant = %t.0, "changing the signing keys failed");
            }
            if let Err(e) = audit::pg::seal(&self.db, t, now()).await {
                tracing::error!(error = %e, tenant = %t.0, "sealing the audit log failed");
            }
        }
        if let Err(e) = self.reports.deliver().await {
            tracing::warn!(error = %e, "answers to reports were not fetched");
        }
        // After the seals: the journal takes what is sealed.
        if let Some(backups) = &self.backups
            && let Err(e) = backups.every_minute(now()).await
        {
            tracing::error!(error = %e, "the backup failed");
        }
        if let Err(e) = self.tell_what_is_late().await {
            tracing::error!(error = %e, "nobody was told that a backup is late");
        }
    }

    /// Writes the mails of the day, once the hour has struck. If it stops in the
    /// middle, the next one writes the same mails, and they go out once.
    async fn send_the_day(&self, t: TenantId) -> Result<()> {
        for day in self.letters.notifications.due(t).await? {
            let person = self.accounts.by_id(t, day.account).await?;
            // Whoever cannot sign in gets no mails of every day.
            if let Some(a) = person.filter(|a| a.check_open().is_ok()) {
                self.letters.summary(t, &a.reader(), &day).await?;
            }
            self.letters.notifications.told(t, &day).await?;
        }
        Ok(())
    }

    /// Tells the logs and the administrators when another instance writes, or
    /// one goes on alone (FR-1315). The new writer writes a backup at once:
    /// the journal of the other one lies on the other machine (FR-1311).
    pub async fn tell_who_writes(&self) -> Result<()> {
        let Some(new) = instance::pg::untold(&self.db).await? else {
            return Ok(());
        };
        let action = match (new.by.as_str(), &new.alone) {
            _ if new.term == 0 => "instance.single",
            _ if !new.changed && new.alone.is_none() => "instance.together",
            // It has no copy yet, so it is alone, too.
            ("hand_over", _) if new.changed => "instance.hand_over",
            ("take_over" | "itself", _) if new.changed => "instance.take_over",
            _ => "instance.alone",
        };
        let by_person = match action {
            "instance.take_over" => new.by == "take_over",
            "instance.alone" => new.alone.as_ref().is_some_and(|a| a.by_person),
            "instance.together" => false,
            _ => true,
        };
        if new.changed
            && let Some(backups) = &self.backups
            && let Err(e) = backups.dump(now()).await
        {
            tracing::error!(error = %e, "the new writer has no backup of its own yet");
        }
        let said = format!("number:{}", new.term);
        for t in self.sites.tenants.all().await? {
            let origin = if by_person {
                Origin::command()
            } else {
                Origin::clockwork()
            };
            let mut note = origin.note(now(), action, "instance", new.writer);
            note.after = Some(said.clone());
            let news = match action {
                "instance.together" | "instance.single" => None,
                "instance.alone" => Some(News::Alone {
                    writer: new.writer,
                    since: new.alone.as_ref().map_or(Time::UNIX_EPOCH, |a| a.since),
                }),
                _ => Some(News::Writes {
                    writer: new.writer,
                    by_person,
                    term: new.term,
                }),
            };
            self.accounts.note_instance(t, &note, news).await?;
        }
        instance::pg::told(&self.db, &new).await
    }

    async fn tell_what_is_late(&self) -> Result<()> {
        if self.backups.is_none() && self.health.two.is_none() {
            return Ok(());
        }
        for (what, since) in self.health.to_tell(now()).await? {
            for t in self.sites.tenants.all().await? {
                let news = News::Late(what, since);
                self.accounts.tell_admins(t, news).await?;
            }
        }
        Ok(())
    }

    pub fn logouts(&self) -> Logouts {
        Logouts {
            provider: self.provider.clone(),
            sites: self.sites.clone(),
        }
    }

    /// Serves the API, what programs ask for, the probes and the web app, if
    /// there is one.
    pub fn router(&self, cfg: &Config, web: Option<webui::Files>) -> Router {
        let accounts = account::rpc::Handler {
            service: self.accounts.clone(),
            plain_http: cfg.plain_http,
            trust_proxy: cfg.trust_proxy,
            may_report: self.reports.inbox.is_some(),
        };
        let rights = Arc::new(permission::rpc::Handler(self.rights.clone()));
        let guard = account::rpc::Guard {
            accounts: accounts.clone(),
            weigher: rights.clone(),
        };
        let in_programs = Arc::new(idp_core::notification::InPrograms {
            programs: Arc::new(notification::pg::Store(self.db.clone())),
            asks: Arc::new(self.hub.clone()),
            now,
        });
        let programs = provider::http::Handler {
            service: self.provider.clone(),
            signer: Arc::new(sign::Signer(self.keys.clone())),
            epoch: self.epoch,
            beside: &[
                ("authorization_challenge_endpoint", typed::CHALLENGE),
                ("idp_password_endpoint", typed::PASSWORD),
            ],
            everywhere: cfg.plain_http,
        };
        let moves = moves::Moves {
            provider: self.provider.clone(),
            accounts: self.accounts.clone(),
            browsers: accounts.clone(),
        };
        let programs = provider::http::for_browsers(programs.clone())
            .merge(agents::for_browsers(self.agents.clone()))
            .layer(middleware::from_fn_with_state(accounts.clone(), visitor))
            .merge(
                provider::http::for_programs(programs.clone())
                    .merge(rights::router(rights::Handler {
                        provider: self.provider.clone(),
                        rights: self.rights.clone(),
                        agents: self.agents.clone(),
                        bell: self.bells[0].clone(),
                        waiting: Arc::default(),
                        everywhere: cfg.plain_http,
                    }))
                    .merge(typed::router(typed::Handler {
                        provider: self.provider.clone(),
                        accounts: self.accounts.clone(),
                        everywhere: cfg.plain_http,
                    }))
                    .merge(events::router(events::Handler {
                        provider: self.provider.clone(),
                        streams: self.streams.clone(),
                        signer: programs.signer.clone(),
                        bell: self.bells[1].clone(),
                        waiting: Arc::default(),
                        everywhere: cfg.plain_http,
                    }))
                    .merge(outposts::router(outposts::Handler {
                        outposts: self.outposts.clone(),
                        provider: self.provider.clone(),
                        bell: self.bells[1].clone(),
                        waiting: Arc::default(),
                        everywhere: cfg.plain_http,
                    }))
                    .merge(self.channels(&in_programs, cfg.plain_http))
                    .merge(agents::for_apps(self.agents.clone()))
                    .merge(authzen::router(authzen::Handler {
                        provider: self.provider.clone(),
                        rights: self.rights.clone(),
                        everywhere: cfg.plain_http,
                    }))
                    .merge(pairing::router(pairing::Handler {
                        service: self.provider.clone(),
                        outposts: self.outposts.clone(),
                        lines: self.lines.clone(),
                    }))
                    .layer(middleware::from_fn_with_state(accounts.clone(), caller)),
            );
        let programs_rpc = provider::rpc::Handler {
            service: self.provider.clone(),
            lines: self.lines.clone(),
            browser: {
                let accounts = accounts.clone();
                Box::new(move |headers| accounts.browser_of(headers).map(str::to_owned))
            },
        };
        let agents_rpc = agent::rpc::Handler {
            service: self.agents.clone(),
            place: {
                let accounts = accounts.clone();
                Box::new(move |ctx| {
                    let browser = accounts.browser_of(ctx.headers())?.to_owned();
                    let site = ctx.extensions().get::<Site>()?;
                    Some((browser, agents::issuer(site)))
                })
            },
        };
        let accounts = Arc::new(accounts);
        let rpc = SignInServiceExt::register(accounts.clone(), connectrpc::Router::new());
        let rpc = MeServiceExt::register(accounts.clone(), rpc);
        let rpc = FactorServiceExt::register(accounts.clone(), rpc);
        let rpc = JoinServiceExt::register(accounts.clone(), rpc);
        let rpc = RecoveryServiceExt::register(accounts.clone(), rpc);
        let rpc = AddressServiceExt::register(accounts.clone(), rpc);
        let rpc = PeopleServiceExt::register(accounts, rpc);
        let tenants = tenant::rpc::Handler(self.sites.tenants.clone());
        let rpc = SettingsServiceExt::register(Arc::new(tenants), rpc);
        let upstreams = upstream::rpc::Handler {
            service: self.upstreams.clone(),
            back: |extensions| {
                let site = extensions.get::<idp_core::account::Site>();
                site.map(upstreams::back).unwrap_or_default()
            },
        };
        let rpc = UpstreamServiceExt::register(Arc::new(upstreams), rpc);
        let rpc = LogServiceExt::register(Arc::new(audit::rpc::Handler(self.log.clone())), rpc);
        let mails = mail::rpc::Handler {
            service: self.letters.mails.clone(),
            writer: Arc::new(self.letters.clone()),
            server: cfg.smtp_host.clone(),
            from: cfg.mail_from.clone(),
        };
        let rpc = RightsServiceExt::register(rights, rpc);
        let health = Arc::new(health::rpc::Handler(self.health.clone()));
        let rpc = HealthServiceExt::register(health, rpc);
        let rpc = MailServiceExt::register(Arc::new(mails), rpc);
        let outposts = outpost::rpc::Handler {
            service: self.outposts.clone(),
            lines: self.lines.clone(),
        };
        let rpc = OutpostServiceExt::register(Arc::new(outposts), rpc);
        let programs_rpc = Arc::new(programs_rpc);
        let rpc = ProgramServiceExt::register(programs_rpc.clone(), rpc);
        let rpc = PairingServiceExt::register(programs_rpc.clone(), rpc);
        let rpc = VisitServiceExt::register(programs_rpc, rpc);
        let rpc = MoveServiceExt::register(Arc::new(moves), rpc);
        let rpc = AgentServiceExt::register(Arc::new(agents_rpc), rpc);
        let reports = report::rpc::Handler(self.reports.clone());
        let rpc = ReportServiceExt::register(Arc::new(reports), rpc);
        let notifications = notification::rpc::Handler {
            service: self.letters.notifications.clone(),
            programs: in_programs,
        };
        let rpc = NotificationServiceExt::register(Arc::new(notifications), rpc);
        let deletions = stream::rpc::Handler(self.streams.clone());
        let rpc = DeletionServiceExt::register(Arc::new(deletions), rpc);
        let rpc = ConnectRpcService::new(rpc)
            .with_limits(
                Limits::default()
                    .with_max_request_body_size(MAX_REQUEST)
                    .with_max_message_size(MAX_REQUEST),
            )
            .with_interceptor(guard);

        let mut router = Router::new();
        for service in SERVICES {
            router = router.route_service(&format!("/idp.v1.{service}/{{method}}"), rpc.clone());
        }
        if let Some(files) = web {
            router = router.fallback(move |method: Method, uri: Uri| async move {
                webui::serve(files, &method, uri.path())
            });
        }
        router
            .layer(middleware::from_fn(same_origin))
            // Other sites send their people here, and programs call: they come
            // after the check for the same origin.
            .merge(programs)
            .layer(middleware::from_fn_with_state(self.sites.clone(), by_host))
            // The probes come after the host: whoever asks them knows none.
            .merge(
                Router::new()
                    .route("/healthz", get(|| async { "ok" }))
                    .route("/readyz", get(ready))
                    .with_state(self.db.clone()),
            )
            .merge(
                Router::new()
                    .route("/metrics", get(metrics))
                    .with_state(self.health.clone()),
            )
            .layer(middleware::from_fn(headers))
    }
}

impl Parts {
    /// Where programs open their channels.
    fn channels(
        &self,
        programs: &Arc<idp_core::notification::InPrograms>,
        everywhere: bool,
    ) -> Router {
        let door = notification::rpc::Door(Channels {
            provider: self.provider.clone(),
            programs: programs.clone(),
            hub: self.hub.clone(),
        });
        let rpc = ChannelServiceExt::register(Arc::new(door), connectrpc::Router::new());
        let limits = Limits::default().with_max_message_size(channel::MAX_MESSAGE);
        let rpc = ConnectRpcService::new(rpc).with_limits(limits);
        let mut router = Router::new();
        for path in channel::INTERNAL {
            router = router.route_service(path, rpc.clone());
        }
        router.layer(middleware::from_fn_with_state(
            everywhere,
            rights::only_inside,
        ))
    }
}

async fn ready(State(db): State<Db>) -> Response {
    let ping = sqlx::query("SELECT 1").execute(db.no_tenant());
    match tokio::time::timeout(Duration::from_secs(1), ping).await {
        Ok(Ok(_)) => "ok".into_response(),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response(),
    }
}

/// Numbers for whoever watches the machines, at the internal address only.
async fn metrics(State(health): State<Arc<Health>>, req: Request) -> Response {
    if req.extensions().get::<Inside>().is_none() && !health.sites.plain_http {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match health.metrics(now()).await {
        Ok(text) => text.into_response(),
        Err(e) => {
            tracing::error!(error = %e, "the numbers were not found");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response()
        }
    }
}

/// The host a request names. HTTP/2 names it in the URI, HTTP/1 in a header.
fn host(req: &Request) -> Option<&str> {
    let header = req.headers().get(header::HOST);
    let header = header.and_then(|v| v.to_str().ok());
    req.uri().authority().map(|a| a.as_str()).or(header)
}

/// Finds the tenant before anything else runs. An unknown host gets nothing,
/// and there is no default (T24). The internal name serves only what programs
/// ask for, and only at its own address, where idp shows its own certificate;
/// in development also at the other one.
async fn by_host(State(sites): State<Sites>, mut req: Request, next: Next) -> Response {
    if !sites.open.load(Ordering::Relaxed) {
        let closed = "idp was restored from a backup and is not open yet";
        return (StatusCode::SERVICE_UNAVAILABLE, closed).into_response();
    }
    let inside = req.extensions().get::<Inside>().is_some();
    if inside {
        // No proxy stands before it, so nobody says for others who they are.
        req.headers_mut().remove("x-forwarded-for");
    }
    let own = pairing::INTERNAL;
    let mut for_programs = provider::http::INTERNAL
        .iter()
        .chain(rights::INTERNAL)
        .chain(events::INTERNAL)
        .chain(typed::INTERNAL)
        .chain(outposts::INTERNAL)
        .chain(channel::INTERNAL)
        .chain(authzen::INTERNAL)
        .chain(own);
    let for_programs = for_programs.any(|p| *p == req.uri().path());
    let serves = |side: Side| match side {
        Side::Public => !inside,
        Side::Internal => for_programs && (inside || sites.plain_http),
    };
    let found = sites.tenants.find(host(&req).unwrap_or_default()).await;
    match found {
        Ok(Some((t, side))) if serves(side) => {
            let origin = sites.origin(&t);
            let asked = match (side, &t.internal_host) {
                (Side::Internal, Some(host)) => sites.address(host),
                _ => origin.clone(),
            };
            req.extensions_mut().insert(provider::http::Asked(asked));
            req.extensions_mut().insert(Site {
                tenant: t.id,
                issuer: origin.clone(),
                may_ask: t.programs_may_ask,
            });
            req.extensions_mut().insert(idp_core::account::Site {
                tenant: t.id,
                name: t.name,
                origin,
                open_sign_up: t.open_sign_up,
            });
            next.run(req).await
        }
        Ok(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
        Err(e) => {
            tracing::error!(error = %e, "the tenant of a request was not found");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable").into_response()
        }
    }
}

fn peer(req: &Request) -> Option<IpAddr> {
    req.extensions().get::<PeerAddr>().map(|p| p.0.ip())
}

/// How strongly somebody signed in, in the words programs read
/// (docu/accounts.md, "Ways to sign in").
fn strength(s: &Session) -> &'static str {
    match s.strength() {
        Strength::One => "1",
        Strength::Two => "2",
        Strength::Passkey => "phr",
    }
}

/// With what, in the words of RFC 8176.
fn ways(s: &Session) -> Vec<String> {
    let words = s.methods.iter().flat_map(|m| match m {
        Way::Password => &["pwd"][..],
        Way::App | Way::Recovery => &["otp"],
        Way::Passkey => &["swk", "user"],
        // The standard has no words for them.
        Way::Upstream | Way::Emergency => &[],
    });
    words.map(|w| (*w).to_owned()).collect()
}

/// A browser in the words of programs.
fn visitor_of(visit: account::rpc::Visit) -> Visitor {
    Visitor {
        browser: visit.browser,
        address: visit.address,
        login: visit.me.map(|me| Login {
            account: me.session.account,
            session: me.session.id,
            signed_in_at: me.session.signed_in_at,
            acr: strength(&me.session).to_owned(),
            amr: ways(&me.session),
        }),
    }
}

/// Finds out who sits at a browser that a program has sent here.
async fn visitor(
    State(accounts): State<account::rpc::Handler>,
    Extension(site): Extension<Site>,
    mut req: Request,
    next: Next,
) -> Response {
    let visit = match accounts.visit(req.headers(), peer(&req), site.tenant).await {
        Ok(visit) => visit,
        Err(e) => return provider::http::broken(&e),
    };
    let new_cookie = visit.new_cookie.clone();
    req.extensions_mut().insert(visitor_of(visit));
    let mut res = next.run(req).await;
    let cookie = new_cookie.map(|c| HeaderValue::from_str(&c));
    if let Some(Ok(cookie)) = cookie {
        res.headers_mut().append(header::SET_COOKIE, cookie);
    }
    res
}

/// Notes from where a program calls.
async fn caller(
    State(accounts): State<account::rpc::Handler>,
    mut req: Request,
    next: Next,
) -> Response {
    let address = accounts.address(req.headers(), peer(&req));
    req.extensions_mut().insert(provider::http::Caller(address));
    next.run(req).await
}

/// A page of another site cannot use the session cookie: refuses a browser's
/// cross-origin request that could change something. The same rule as Go's
/// `http.CrossOriginProtection`; requests without these headers do not come
/// from a browser.
async fn same_origin(req: Request, next: Next) -> Response {
    if !is_same_origin(&req) {
        return (StatusCode::FORBIDDEN, "cross-origin request refused").into_response();
    }
    next.run(req).await
}

pub(crate) fn is_same_origin(req: &Request) -> bool {
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        return true;
    }
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    match (header("sec-fetch-site"), header("origin")) {
        (Some(site), _) => matches!(site, "same-origin" | "none"),
        (None, Some(origin)) => {
            let origin = origin.split_once("://").map(|(_, host)| host);
            origin.is_some() && origin == host(req)
        }
        (None, None) => true,
    }
}

/// The headers every answer carries.
async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        res.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    // Only the pages of the app bring their own (webui.rs); nothing else is
    // to be looked at.
    res.headers_mut()
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(
            "default-src 'none'; frame-ancestors 'none'",
        ));
    res
}

#[cfg(test)]
mod tests {
    //! The API tests (webui/tests/api) run without the web app, so this one
    //! puts both together.

    use axum::body::{Body, to_bytes};
    use tower::ServiceExt;

    use super::*;
    use crate::db::testdb;

    const APP: webui::Files = |path| {
        let (text, mime) = match path {
            "index.html" => ("the app", "text/html"),
            "favicon.svg" => ("<svg/>", "image/svg+xml"),
            "_app/immutable/chunk.js" => ("js", "text/javascript"),
            _ => return None,
        };
        Some((text.as_bytes().into(), mime.into()))
    };

    #[tokio::test]
    async fn app_and_api_together() {
        testdb::with(async |db| {
            let cfg = Config::load(|name| (name == "IDP_DATABASE_URL").then(|| "unused".into()));
            let cfg = cfg.unwrap();
            let keys = Keys::parse(&Keys::new_line()).unwrap();
            let parts = Parts::new(&cfg, db, keys).await.unwrap();
            let me = idp_core::kernel::Origin::command();
            let made = parts
                .sites
                .tenants
                .create(&me, "id.test", Some("id.internal"), "T");
            made.await.unwrap();
            let app = parts.router(&cfg, Some(APP));

            let keep = "public, max-age=31536000, immutable";
            for (method, host, path, status, text, cache) in [
                ("GET", "id.test", "/", 200, "the app", "no-cache"),
                ("GET", "ID.test", "/account", 200, "the app", "no-cache"),
                ("GET", "id.test", "/favicon.svg", 200, "<svg/>", "no-cache"),
                (
                    "GET",
                    "id.test",
                    "/_app/immutable/chunk.js",
                    200,
                    "js",
                    keep,
                ),
                (
                    "GET",
                    "id.test",
                    "/_app/immutable/old.js",
                    404,
                    "not found",
                    "",
                ),
                ("POST", "id.test", "/", 405, "method not allowed", ""),
                ("POST", "id.test", "/idp.v1.Nobody/Nothing", 405, "", ""),
                (
                    "POST",
                    "id.test",
                    "/idp.v1.MeService/GetMe",
                    401,
                    "sign in",
                    "",
                ),
                ("POST", "id.test", "/idp.v1.MeService/Nothing", 501, "", ""),
                // Whoever asks for the health knows no host.
                ("GET", "10.0.0.7:8860", "/healthz", 200, "ok", ""),
                ("GET", "", "/readyz", 200, "ok", ""),
                // An unknown host, and the internal name of a known one.
                ("GET", "other.test", "/", 404, "not found", ""),
                ("GET", "", "/", 404, "not found", ""),
                ("GET", "id.internal", "/", 404, "not found", ""),
                // Programs ask under both names; people have one.
                (
                    "GET",
                    "id.internal",
                    "/oauth/keys",
                    200,
                    "ES256",
                    "public, max-age=300",
                ),
                (
                    "GET",
                    "id.internal",
                    "/oauth/authorize",
                    404,
                    "not found",
                    "",
                ),
                (
                    "GET",
                    "id.test",
                    "/.well-known/openid-configuration",
                    200,
                    "\"https://id.test/oauth/token\"",
                    "public, max-age=300",
                ),
                ("GET", "id.test", "/oauth/authorize", 303, "", "no-store"),
                (
                    "POST",
                    "id.internal",
                    "/idp.v1.SignInService/BeginAttempt",
                    404,
                    "not found",
                    "",
                ),
            ] {
                let mut req = Request::builder()
                    .method(method)
                    .uri(path)
                    .header(header::HOST, host)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap();
                if host == "id.internal" {
                    req.extensions_mut().insert(Inside);
                }
                let res = app.clone().oneshot(req).await.unwrap();
                let got = res.headers().get(header::CACHE_CONTROL);
                let got = got.map_or("", |v| v.to_str().unwrap()).to_owned();
                assert_eq!(
                    (res.status().as_u16(), got.as_str()),
                    (status, cache),
                    "{method} {host}{path}"
                );
                assert_eq!(res.headers()["x-frame-options"], "DENY");
                // Only the app may load anything, and only its own files.
                let policy = res.headers()["content-security-policy"].to_str().unwrap();
                assert!(policy.contains("default-src 'none'"), "{path}: {policy}");
                assert_eq!(
                    policy.contains("script-src 'self'"),
                    text == "the app",
                    "{path}: {policy}"
                );
                let body = to_bytes(res.into_body(), 1 << 16).await.unwrap();
                let body = String::from_utf8_lossy(&body);
                assert!(body.contains(text), "{method} {host}{path}: {body}");
            }

            // The numbers are for the machines around it, not for the internet.
            for (inside, status) in [(false, 404), (true, 200)] {
                let mut req = Request::get("/metrics").body(Body::empty()).unwrap();
                if inside {
                    req.extensions_mut().insert(Inside);
                }
                let res = app.clone().oneshot(req).await.unwrap();
                assert_eq!(res.status(), status);
            }

            // Without its own certificate idp does not answer to that name.
            let req = Request::get("/oauth/keys").header(header::HOST, "id.internal");
            let res = app.clone().oneshot(req.body(Body::empty()).unwrap());
            assert_eq!(res.await.unwrap().status(), 404);

            // With HTTPS, as every installation has it (FR-062).
            let req = Request::post("/idp.v1.SignInService/BeginAttempt")
                .header(header::HOST, "id.test")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap();
            let res = app.oneshot(req).await.unwrap();
            let cookie = res.headers()[header::SET_COOKIE].to_str().unwrap();
            assert!(cookie.starts_with("__Host-idp_browser="), "{cookie}");
            let end = "; Path=/; Max-Age=34560000; HttpOnly; SameSite=Lax; Secure";
            assert!(cookie.ends_with(end), "{cookie}");
        })
        .await;
    }
}
