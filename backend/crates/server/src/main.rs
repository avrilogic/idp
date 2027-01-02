//! Runs the service and the commands for whoever has the machine. They work
//! while the service is down; what they do is in the audit log.

use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use idp_core::account::{News, OnMachine};
use idp_core::kernel::{Algorithm, Duration as Span, Kind, Origin, Result, TenantId, refusal};
use idp_core::provider::{New, NewPairing, Proof, Settings};
use idp_server::config::{self, Config};
use idp_server::instance::{Answering, Instance};
use idp_server::seal::Keys;
use idp_server::{
    Parts, VERSION, audit, backup, db, inside, instance, outpost, pairing, restore, webui,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const USAGE: &str = "usage:
  idp serve                 bring the database up to date and serve
  idp migrate               only bring the database up to date
  idp healthcheck           for the container, which has no curl
  idp seal new-key          print a new line for IDP_SEALING_KEY_FILE

  idp tenant create         --host <host> --name <name> [--internal-host <host>]
                            [--gather-minutes <0 to 10>]
  idp account create        --host <host> --email <e-mail> --name <name> [--admin]
  idp account suspend       --host <host> --email <e-mail>
  idp account resume        --host <host> --email <e-mail>
  idp account unlock-password --host <host> --email <e-mail>
  idp account give-admin --host <host> --email <e-mail>
  idp account take-admin --host <host> --email <e-mail>
  idp account start-over    --host <host> --email <e-mail>
                            (removes passkeys, app and codes, prints a new password)
  idp audit check           --host <host>

  idp emergency sign-in     --host <host> --email <e-mail>
                            (prints a link for an administrator, 15 minutes, once)
  idp emergency end-sessions --host <host> --all
  idp keys rotate           --host <host> --now
  idp seal new-key | rotate
  idp backup new-key | now  [--of-old-data]
  idp restore               --from <file> [--journal <folder>] --key <file>
                            (into an empty database; the private backup key, - reads it from the input)
  idp restore               --open
                            (lets people sign in again, when you have read what is lost)
  idp backchannel ca        (prints idp's own CA, for the services)

  idp instance new-key      (a key and its certificate, for IDP_INSTANCE_KEY_FILE)
  idp instance certificate  (the certificate alone, for the other machine)
  idp instance status       which of two instances writes, and whether the other one follows
  idp instance hand-over    the other one writes from now on; nothing is lost
  idp instance take-over    --the-other-is-off [--yes]
                            (a copy writes from now on, because the other one is gone)
  idp instance alone        (the writer goes on without the other one; also begins with two)
  idp instance single       (there is one instance again)
  idp witness               knows at a third place which of the two writes
  idp outpost               guards apps without a login, beside a reverse proxy
                            (docu/outposts.md)

  idp client create         --host <host> --id <id> --name <name> --redirect <address>...
                            [--after-logout <address>...] [--backchannel-logout <address>]
                            [--everybody]
                            [--public | --key <file>] [--no-pkce] [--rs256]
  idp client pair           --host <host> [--name <name>] [--at <host of the program>]
                            [--for 15m|1h|1d|7d] [--anew <id>]
                            (prints one line; a program that gets it connects itself.
                            Works once, for an hour. With --anew that program gets a
                            new key, and what it had before does not count any more)
  idp client allow          --host <host> --id <id> --email <e-mail>
  idp client forbid         --host <host> --id <id> --email <e-mail>
  idp client new-secret     --host <host> --id <id> [--key <file>]
  idp client remove         --host <host> --id <id>

--host is the public host of a tenant. A client is a program people sign in to
(docu/programs.md). Settings come from IDP_* environment
variables (docu/configuration.md).";

/// The image tag; the Dockerfile sets it.

#[tokio::main]
async fn main() -> ExitCode {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        // PostgreSQL's "already exists, skipping" at every start is no news.
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,sqlx::postgres::notice=warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("idp: {e}");
            ExitCode::FAILURE
        }
    }
}

/// So long a command waits for its mails, after it has said what it did.
const MAILS_OF_A_COMMAND: Duration = Duration::from_secs(30);
/// How long a connection may wait for its next request. Longer than the 60
/// seconds a proxy such as nginx keeps one open: whoever closes first must be
/// the proxy, or a request now and then meets a closed door (502).
const IDLE: Duration = Duration::from_secs(120);
/// So long the service does when it stops. Docker ends it after ten seconds.
const MAILS_AT_THE_END: Duration = Duration::from_secs(5);

async fn run(args: &[String]) -> Result<()> {
    let words = args.iter().take_while(|a| !a.starts_with("--"));
    let words: Vec<&str> = words.map(String::as_str).collect();
    let flags = Flags(&args[words.len()..]);
    match words[..] {
        ["serve"] => return serve().await,
        ["healthcheck"] => return healthcheck().await,
        ["witness"] => return instance::witness::run(&config::witness()?, stop_signal()).await,
        ["outpost"] => {
            let settings = config::outpost()?.ok_or_else(|| {
                let text = "IDP_OUTPOST_FILE is missing: where the outpost keeps its state";
                refusal(Kind::Invalid, text)
            })?;
            return outpost::run::run(&settings, stop_signal()).await;
        }
        ["instance", what] => return instance_command(what, &flags).await,
        ["migrate"] => {
            db::open(&Config::from_env()?.database_url).await?;
            println!("the database is up to date");
            return Ok(());
        }
        ["seal", "new-key"] => {
            println!("{}", Keys::new_line());
            return Ok(());
        }
        ["backup", "new-key"] => {
            let (private, public) = backup::new_key();
            println!("# The private half, for the password safe and nowhere else:\n{private}\n");
            println!("# The public half, for IDP_BACKUP_KEY:\n{public}");
            return Ok(());
        }
        _ => {}
    }

    let command = words.join(" ");
    let known: &[&str] = match command.as_str() {
        "tenant create" => &["--host", "--name", "--internal-host", "--gather-minutes"],
        "account create" => &["--host", "--email", "--name", "--admin"],
        "account suspend"
        | "account resume"
        | "account unlock-password"
        | "account give-admin"
        | "account take-admin"
        | "account start-over" => &["--host", "--email"],
        "audit check" => &["--host"],
        "emergency sign-in" => &["--host", "--email"],
        "emergency end-sessions" => &["--host", "--all"],
        "keys rotate" => &["--host", "--now"],
        "seal rotate" | "backchannel ca" => &[],
        "backup now" => &["--of-old-data"],
        "restore" => &["--from", "--journal", "--key", "--open"],
        "client create" => &[
            "--host",
            "--id",
            "--name",
            "--redirect",
            "--after-logout",
            "--backchannel-logout",
            "--everybody",
            "--public",
            "--key",
            "--no-pkce",
            "--rs256",
        ],
        "client pair" => &["--host", "--name", "--at", "--for", "--anew"],
        "client allow" | "client forbid" => &["--host", "--id", "--email"],
        "client new-secret" => &["--host", "--id", "--key"],
        "client remove" => &["--host", "--id"],
        _ => return Err(refusal(Kind::Invalid, USAGE)),
    };
    flags.only(known)?;
    let me = Origin::command();
    if command == "seal rotate" {
        return seal_rotate(&me).await;
    }
    if command == "restore" {
        return restore(&flags).await;
    }
    if command == "backup now" {
        let cfg = Config::from_env()?;
        let db = match flags.has("--of-old-data") {
            // Of an instance that may not write any more, before follow.sh
            // throws its data away. Nothing is changed in it.
            true => db::connect_only(&cfg.database_url).await?,
            false => Parts::open(&cfg).await?.db,
        };
        let backups = idp_server::backups(&cfg, &db)?.ok_or_else(|| {
            refusal(
                Kind::Precondition,
                "set IDP_BACKUP_DIR and IDP_BACKUP_KEY first",
            )
        })?;
        let (name, rows) = backups.dump(idp_server::now()).await?;
        println!("wrote {name} with {rows} rows");
        return Ok(());
    }
    if command == "backchannel ca" {
        let (cfg, db) = (
            Config::from_env()?,
            Parts::open(&Config::from_env()?).await?.db,
        );
        let keys = Keys::load(&cfg.sealing_key_file)?;
        print!("{}", inside::ca_certificate(&db, &keys).await?);
        return Ok(());
    }
    let host = flags.need("--host")?;
    if command == "tenant create" {
        let name = flags.need("--name")?;
        let internal = flags.get("--internal-host");
        let minutes = flags.get("--gather-minutes").map(str::parse).transpose();
        let minutes =
            minutes.map_err(|_| refusal(Kind::Invalid, "--gather-minutes is a number"))?;
        let parts = Parts::open(&Config::from_env()?).await?;
        let t = parts
            .sites
            .tenants
            .create(&me, host, internal, name)
            .await?;
        if let Some(minutes) = minutes {
            let (open, ask) = (t.open_sign_up, t.programs_may_ask);
            let changed = parts
                .sites
                .tenants
                .change(t.id, &me, name, open, ask, minutes);
            changed.await?;
        }
        println!("tenant {} created for {}", t.name, t.host);
        return Ok(());
    }

    let parts = Parts::open(&Config::from_env()?).await?;
    let done = in_tenant(&parts, host, &me, &command, &flags).await;
    // Also after a refusal: something may have been told before it.
    parts.letters.sent(MAILS_OF_A_COMMAND).await;
    done
}

/// The commands about what one tenant has.
async fn in_tenant(
    parts: &Parts,
    host: &str,
    me: &Origin,
    command: &str,
    flags: &Flags<'_>,
) -> Result<()> {
    let (t, accounts) = (parts.sites.tenants.named(host).await?.id, &parts.accounts);
    if command == "audit check" {
        return match audit::pg::check(&parts.db, t).await? {
            Ok(entries) => {
                println!("{entries} sealed entries, all as they were written");
                Ok(())
            }
            Err(up_to) => Err(refusal(
                Kind::Precondition,
                format!("the entries up to number {up_to} are not those that were sealed"),
            )),
        };
    }
    match command.split_once(' ') {
        Some(("client", "pair")) => return pair(parts, t, me, flags).await,
        Some(("client", what)) => return client(parts, t, me, what, flags).await,
        Some(("emergency" | "keys", _)) => return emergency(parts, t, me, command, flags).await,
        _ => {}
    }
    let email = flags.need("--email")?;
    let who = async || {
        let found = accounts.find(t, email).await?;
        Ok::<_, idp_core::kernel::Error>((found.data().id, found.data().version))
    };
    match command {
        "account create" => {
            let (name, admin) = (flags.need("--name")?, flags.has("--admin"));
            let (a, password) = accounts.create(t, me, email, name, admin).await?;
            println!(
                "account {} created; password (shown once): {password}",
                a.email()
            );
            return Ok(());
        }
        "account start-over" => {
            let password = accounts.start_over(t, me, email).await?;
            println!("done; password (shown once): {password}");
            return Ok(());
        }
        "account suspend" => accounts.suspend(t, me, who().await?.0).await?,
        "account resume" => accounts.resume(t, me, who().await?.0).await?,
        "account give-admin" => accounts.set_admin(t, me, who().await?, true).await?,
        "account take-admin" => accounts.set_admin(t, me, who().await?, false).await?,
        _ => accounts.unlock_password(t, me, who().await?.0).await?,
    }
    println!("done");
    Ok(())
}

/// The commands for a bad day (docu/operations.md, "Emergency").
async fn emergency(
    parts: &Parts,
    t: TenantId,
    me: &Origin,
    command: &str,
    flags: &Flags<'_>,
) -> Result<()> {
    let accounts = &parts.accounts;
    // What cannot be taken back has to be said in full.
    let sure = |flag: &str, what: &str| match flags.has(flag) {
        true => Ok(()),
        false => Err(refusal(
            Kind::Invalid,
            format!("{what}; if you want that, add {flag}"),
        )),
    };
    match command {
        "emergency sign-in" => {
            let who = accounts.find(t, flags.need("--email")?).await?;
            let token = accounts.emergency_link(t, me, who.data().id).await?;
            println!("open this within 15 minutes; it works once:\n");
            println!("{}/emergency#{token}", parts.sites.origin_of(t).await?);
        }
        "emergency end-sessions" => {
            sure("--all", "this signs everybody out, everywhere")?;
            accounts.end_everything(t, me).await?;
            println!("done; programs with back-channel logout are being told");
        }
        _ => {
            sure(
                "--now",
                "this replaces the signing keys at once, and nothing signed with the old ones counts any more",
            )?;
            parts.keys.replace(t, me).await?;
            accounts
                .tell_admins(t, News::OnMachine(OnMachine::SigningKeys))
                .await?;
            println!("done; programs fetch the new keys by themselves");
        }
    }
    Ok(())
}

/// Brings a backup back, or opens sign-in after that.
async fn restore(flags: &Flags<'_>) -> Result<()> {
    let cfg = Config::from_env()?;
    let now = idp_server::now();
    if flags.has("--open") {
        let parts = Parts::open(&cfg).await?;
        restore::open(&parts.db, now).await?;
        for t in parts.sites.tenants.all().await? {
            parts
                .accounts
                .tell_admins(t, News::OnMachine(OnMachine::Restored))
                .await?;
        }
        parts.letters.sent(MAILS_OF_A_COMMAND).await;
        println!("people can sign in again; an idp that runs notices it within a few seconds");
        return Ok(());
    }
    let key = match flags.need("--key")? {
        "-" => typed_key()?,
        file => std::fs::read_to_string(file)
            .map_err(|e| refusal(Kind::Invalid, format!("--key: {e}")))?,
    };
    let (from, journal) = (flags.need("--from")?, flags.get("--journal"));
    let db = db::connect_only(&cfg.database_url).await?;
    let done = restore::restore(&db, from.as_ref(), journal.map(AsRef::as_ref), &key, now).await?;
    println!("restored the backup of {}", done.made_at);
    match done.journal {
        restore::Journal::UpTo(at) => println!("and the journal up to {at}"),
        restore::Journal::NothingNew(at) => println!(
            "The journal has nothing newer than this backup; its newest file here is\n  {}\n\
             Either nothing happened after the backup, or newer files are missing here; idp cannot tell which.\n\
             It writes a file within a minute after anything happens, also after a sign-in. So look where these\n\
             files came from: if there is one with a later time than the backup, fetch it and restore again, into\n\
             an empty database. Without it, accounts, passkeys and rights that were taken away since are back.",
            backup::name(backup::What::Journal, at)
        ),
        restore::Journal::Missing => println!(
            "WITHOUT a journal: accounts, passkeys and rights that were taken away since are back.\n\
             Look through the people under Administration before you open sign-in."
        ),
    }
    if !done.ended.is_empty() {
        println!("\nended again, as it was after the backup:");
        for e in &done.ended {
            let whose = e.email.as_ref().unwrap_or(&e.object);
            println!("  {}  {}  {whose}", e.at, e.action);
        }
    }
    if !done.lost.is_empty() || !done.tenants.is_empty() {
        println!("\nlost, to be done again:");
        for host in &done.tenants {
            println!("  the tenant {host}");
        }
        for e in &done.lost {
            let whose = e.email.as_ref().unwrap_or(&e.object);
            println!("  {}  {}  {whose}  {}", e.at, e.action, e.what);
        }
    }
    println!("\nEverybody is signed out, and nobody can sign in yet, also when idp runs again.");
    println!("Read the lists above and keep them. Then start idp and run `idp restore --open`.");
    // Says which sealing key is missing, if one is.
    let parts = Parts::open(&cfg).await?;
    if let Some(backups) = &parts.backups {
        // The log counts anew: what is written from now on does not go with
        // the older backups.
        backups.dump(idp_server::now()).await?;
    }
    Ok(())
}

/// Reads the private half of the backup key from somebody who pastes it, or
/// from a pipe.
fn typed_key() -> Result<String> {
    if std::io::stdin().is_terminal() {
        eprintln!("paste the private half of the backup key (AGE-SECRET-KEY-…) and press Enter:");
    }
    for line in std::io::stdin().lines() {
        let line = line?;
        if line.trim().starts_with("AGE-SECRET-KEY-") {
            return Ok(line);
        }
    }
    let none = "there was no line that begins with AGE-SECRET-KEY-";
    Err(refusal(Kind::Invalid, none))
}

/// Seals everything with the first key of the file.
async fn seal_rotate(me: &Origin) -> Result<()> {
    let cfg = Config::from_env()?;
    let keys = Keys::load(&cfg.sealing_key_file)?;
    let parts = Parts::open(&cfg).await?;
    if let Some(two) = &cfg.two {
        // Else the copy could not take over any more (FR-1312).
        let other = instance::here(two)?.state().await?.other;
        let knows = other.is_some_and(|o| o.keys.iter().any(|id| id == keys.first()));
        if !knows {
            return Err(refusal(
                Kind::Precondition,
                format!(
                    "the other instance does not have the key {} in its file, or does not answer; put it there \
                     and start it again first",
                    keys.first()
                ),
            ));
        }
    }
    for t in parts.sites.tenants.all().await? {
        parts.accounts.note_reseal(t, me, keys.first()).await?;
    }
    let count = idp_server::reseal::rotate(&parts.db, &keys).await?;
    parts.letters.sent(MAILS_OF_A_COMMAND).await;
    println!(
        "{count} values are sealed with the key {} now",
        keys.first()
    );
    println!(
        "take the other keys out of the file and start idp again; keep them in your password safe"
    );
    println!("as long as a backup from before may be needed");
    Ok(())
}

/// Prints the line that connects a program.
async fn pair(parts: &Parts, t: TenantId, me: &Origin, flags: &Flags<'_>) -> Result<()> {
    let length = match flags.get("--for").unwrap_or("1h") {
        "15m" => Span::minutes(15),
        "1h" => Span::HOUR,
        "1d" => Span::DAY,
        "7d" => Span::days(7),
        other => {
            let text = format!("--for is 15m, 1h, 1d or 7d, not {other:?}");
            return Err(refusal(Kind::Invalid, text));
        }
    };
    // First of all: without an internal address there is no line, and then no
    // key shall be left open.
    let line = parts.lines.line(t).await?;
    let text = |name| flags.get(name).unwrap_or_default().to_owned();
    let new = NewPairing {
        name: text("--name"),
        host: text("--at"),
        renews: flags.get("--anew").map(str::to_owned),
        length,
    };
    let (made, key) = parts.provider.new_pairing(t, me, new).await?;
    println!("{}", pairing::with_key(&line, &key));
    let until = made.data().ends_at;
    // Beside the output, which may go into a file.
    eprintln!(
        "it works once, until {} {:02}:{:02} UTC",
        until.date(),
        until.hour(),
        until.minute()
    );
    Ok(())
}

/// The commands for programs people sign in to.
async fn client(
    parts: &Parts,
    t: TenantId,
    me: &Origin,
    what: &str,
    flags: &Flags<'_>,
) -> Result<()> {
    let (programs, id) = (&parts.provider, flags.need("--id")?);
    let key = match flags.get("--key") {
        Some(file) => Some(std::fs::read_to_string(file).map_err(|e| {
            let text = format!("read {file}: {e}");
            refusal(Kind::Invalid, text)
        })?),
        None => None,
    };
    let secret = match what {
        "create" => {
            let proof = match (flags.has("--public"), &key) {
                (true, Some(_)) => {
                    let text = "a public program has no key: --public or --key";
                    return Err(refusal(Kind::Invalid, text));
                }
                (true, None) => Proof::Nothing,
                (false, Some(_)) => Proof::Key,
                (false, None) => Proof::Secret,
            };
            let new = New {
                id: id.to_owned(),
                settings: Settings {
                    name: flags.need("--name")?.to_owned(),
                    // Chosen in the administration, where one sees them.
                    icon: String::new(),
                    redirects: flags.all("--redirect"),
                    after_logout: flags.all("--after-logout"),
                    backchannel_logout: flags.get("--backchannel-logout").map(str::to_owned),
                    algorithm: match flags.has("--rs256") {
                        true => Algorithm::Rs256,
                        false => Algorithm::Es256,
                    },
                    pkce_optional: flags.has("--no-pkce"),
                    // Said in the administration, too.
                    may_type: false,
                    may_move: false,
                },
                proof,
                everybody: flags.has("--everybody"),
            };
            programs.create(t, me, new, key.as_deref()).await?.1
        }
        "new-secret" => programs.add_secret(t, me, id, key.as_deref()).await?,
        "remove" => {
            programs.remove(t, me, id).await?;
            None
        }
        _ => {
            let who = parts.accounts.find(t, flags.need("--email")?).await?;
            let who = who.data().id;
            match what {
                "allow" => programs.allow(t, me, id, who).await?,
                _ => programs.forbid(t, me, id, who).await?,
            }
            None
        }
    };
    match secret {
        Some(secret) => println!("done; secret (shown once): {secret}"),
        None => println!("done"),
    }
    Ok(())
}

/// What stands alone, without a value.
const SWITCHES: &[&str] = &[
    "--of-old-data",
    "--short",
    "--the-other-is-off",
    "--yes",
    "--admin",
    "--all",
    "--everybody",
    "--no-pkce",
    "--now",
    "--open",
    "--public",
    "--rs256",
];

/// The part of the command line that begins with `--`.
struct Flags<'a>(&'a [String]);

impl<'a> Flags<'a> {
    /// Refuses what a command does not know, so that a typing mistake is not
    /// ignored.
    fn only(&self, known: &[&str]) -> Result<()> {
        let mut args = self.0.iter();
        while let Some(name) = args.next() {
            if !known.contains(&name.as_str()) {
                return Err(refusal(
                    Kind::Invalid,
                    format!("{name:?} is not known here\n\n{USAGE}"),
                ));
            }
            if !SWITCHES.contains(&name.as_str()) {
                args.next();
            }
        }
        Ok(())
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        let at = self.0.iter().position(|a| a == name)?;
        self.0.get(at + 1).map(String::as_str)
    }

    /// The values of a name that may be there several times.
    fn all(&self, name: &str) -> Vec<String> {
        let mut found = vec![];
        for (i, arg) in self.0.iter().enumerate() {
            if arg == name {
                found.extend(self.0.get(i + 1).cloned());
            }
        }
        found
    }

    fn need(&self, name: &str) -> Result<&'a str> {
        self.get(name)
            .ok_or_else(|| refusal(Kind::Invalid, format!("{name} is missing\n\n{USAGE}")))
    }
}

/// The commands for two instances. They talk to the idp that runs here.
async fn instance_command(what: &str, flags: &Flags<'_>) -> Result<()> {
    let known: &[&str] = match what {
        "take-over" => &["--the-other-is-off", "--yes"],
        "status" => &["--short"],
        "new-key" | "certificate" | "hand-over" | "alone" | "single" => &[],
        _ => return Err(refusal(Kind::Invalid, USAGE)),
    };
    flags.only(known)?;
    if what == "new-key" {
        print!("{}", instance::tls::new_key()?);
        return Ok(());
    }
    let two = config::Two::from_env()?.ok_or_else(|| {
        let text =
            "there is one instance; IDP_INSTANCE and IDP_OTHER make it two (docu/deployment.md)";
        refusal(Kind::Precondition, text)
    })?;
    if what == "certificate" {
        print!("{}", instance::tls::certificate_pem(&two.key_file)?);
        return Ok(());
    }
    let here = instance::here(&two)?;
    let state = here.state().await.map_err(|_| {
        let text = "idp does not run here; start it first: `serve` finds out who may write, not the command";
        refusal(Kind::Precondition, text)
    })?;
    if what == "status" && flags.has("--short") {
        println!("{}", instance::words::short(&state));
        return Ok(());
    }
    if what == "status" {
        print!("{}", instance::words::status(&state, idp_server::now()));
        return Ok(());
    }
    if what == "take-over" {
        if !flags.has("--the-other-is-off") {
            let text = "if the other one is off and stays off, add --the-other-is-off; if it runs, use hand-over";
            return Err(refusal(Kind::Invalid, text));
        }
        eprintln!("{}", instance::words::age(&state, idp_server::now()));
        if !flags.has("--yes") {
            eprintln!("Type yes to go on:");
            let answer = std::io::stdin().lines().next().transpose()?;
            if answer.is_none_or(|a| a.trim() != "yes") {
                return Err(refusal(Kind::Precondition, "nothing was changed"));
            }
        }
    }
    println!("{}", here.order(what).await?);
    Ok(())
}

async fn serve() -> Result<()> {
    let cfg = Config::from_env()?;
    let (stop, stopping) = watch::channel(false);
    tokio::spawn(async move {
        stop_signal().await;
        let _ = stop.send(true);
    });
    let Some(two) = cfg.two.clone() else {
        let parts = Parts::open(&cfg).await?;
        return serve_people(&cfg, parts, stopping, Answering::default()).await;
    };
    let keys = Keys::load(&cfg.sealing_key_file)?;
    let (me, orders) = Instance::new(two, &cfg.database_url, keys)?;
    let open: instance::Open = Arc::new({
        let me = me.clone();
        move |stopping, answering| {
            let (cfg, me) = (cfg.clone(), me.clone());
            Box::pin(async move {
                let parts = Parts::open_as(&cfg, me).await?;
                serve_people(&cfg, parts, stopping, answering).await
            })
        }
    });
    me.run(orders, open, stopping).await
}

/// Answers people and programs until `stopping`.
async fn serve_people(
    cfg: &Config,
    parts: Parts,
    stopping: watch::Receiver<bool>,
    answering: Answering,
) -> Result<()> {
    let web = webui::embedded();
    if web.is_none() {
        tracing::warn!("no web app built in; serving the API only");
    }
    if cfg.plain_http {
        tracing::warn!("IDP_PLAIN_HTTP is on: cookies travel without encryption; development only");
    }
    let router = parts.router(cfg, web);
    let inside = match cfg.internal_addr.as_str() {
        "" => None,
        addr => {
            let keys = Keys::load(&cfg.sealing_key_file)?;
            let server = inside::Server::new(parts.db.clone(), keys, parts.sites.clone());
            let (listener, addr) = server.listen(addr).await?;
            tracing::info!(%addr, "idp is listening for programs, with its own certificate");
            Some((server, listener))
        }
    };
    let listener = TcpListener::bind(&cfg.addr).await?;
    tracing::info!(addr = %cfg.addr, version = VERSION, "idp is listening");
    answering.yes();

    let jobs = tokio::spawn({
        let parts = parts.clone();
        let certificates = inside.as_ref().map(|(server, _)| server.clone());
        async move {
            let mut minute = tokio::time::interval(Duration::from_mins(1));
            loop {
                minute.tick().await;
                parts.every_minute().await;
                if let Some(Err(e)) = async { Some(certificates.as_ref()?.renew().await) }.await {
                    tracing::error!(error = %e, "renewing the certificates of the internal address failed");
                }
            }
        }
    });
    let ear = tokio::spawn({
        let parts = parts.clone();
        async move { parts.logouts().listen(&parts.db).await }
    });
    let bells = tokio::spawn({
        let parts = parts.clone();
        async move {
            let [rights, events] = &parts.bells;
            tokio::join!(rights.listen(&parts.db), events.listen(&parts.db))
        }
    });

    let door = tokio::spawn({
        let parts = parts.clone();
        async move {
            // `idp restore --open` is another process.
            while !parts.sites.open.load(Ordering::Relaxed) {
                tracing::warn!(
                    "restored from a backup; nobody can sign in before `idp restore --open`"
                );
                tokio::time::sleep(Duration::from_secs(5)).await;
                let open = restore::is_open(&parts.db).await.unwrap_or(false);
                parts.sites.open.store(open, Ordering::Relaxed);
            }
        }
    });

    let teller = tokio::spawn({
        let parts = parts.clone();
        async move {
            while parts.health.two.is_some() {
                if let Err(e) = parts.tell_who_writes().await {
                    tracing::error!(error = %e, "nobody was told which instance writes");
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    });
    let _jobs = Jobs([
        jobs.abort_handle(),
        ear.abort_handle(),
        bells.abort_handle(),
        door.abort_handle(),
        teller.abort_handle(),
    ]);
    let stopped = || {
        let mut stopping = stopping.clone();
        async move {
            let _ = stopping.wait_for(|s| *s).await;
        }
    };
    let (waiting, hub) = (parts.bells.clone(), parts.hub.clone());
    let ending = tokio::spawn({
        let stopped = stopped();
        async move {
            stopped.await;
            // Programs that wait for news would hold up the end.
            waiting.iter().for_each(|b| b.stop());
            hub.stop();
        }
    });
    let for_programs = async {
        match inside {
            Some((server, listener)) => server.serve(listener, router.clone(), stopped()).await,
            None => Ok(()),
        }
    };
    let for_all = connectrpc::axum::serve(listener, router.clone())
        .with_header_read_timeout(IDLE)
        .with_graceful_shutdown(stopped());
    let for_all = async { Ok(for_all.await?) };
    // After the signal: long enough for what is under way.
    let patience = async {
        stopped().await;
        tokio::time::sleep(Duration::from_secs(15)).await;
    };
    tokio::select! {
        done = async { tokio::try_join!(for_all, for_programs) } => {
            done?;
        }
        () = patience => tracing::warn!("stopped with requests still open"),
    }
    ending.abort();
    parts.letters.sent(MAILS_AT_THE_END).await;
    // A change that waits for a copy that is gone would hold it up.
    let _ = tokio::time::timeout(Duration::from_secs(2), parts.db.close()).await;
    Ok(())
}

/// What runs beside the answers. It ends with them, whatever ends them.
struct Jobs<const N: usize>([tokio::task::AbortHandle; N]);

impl<const N: usize> Drop for Jobs<N> {
    fn drop(&mut self) {
        self.0.iter().for_each(|job| job.abort());
    }
}

async fn stop_signal() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("listen for SIGTERM");
        tokio::select! {
            _ = interrupt => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = interrupt.await;
}

/// Asks the local service whether it works.
async fn healthcheck() -> Result<()> {
    if std::env::var("IDP_WITNESS_FILE").is_ok_and(|v| !v.is_empty()) {
        return instance::witness::check(&config::witness()?).await;
    }
    if let Some(two) = config::Two::from_env()? {
        let state = instance::here(&two)?.state().await?;
        let fine = state.open || state.streams;
        return match fine {
            true => Ok(()),
            false => Err(refusal(Kind::Precondition, state.closed)),
        };
    }
    let (addr, path) = match config::outpost()? {
        Some(outpost) => (outpost.listen, "/healthz"),
        None => (config::addr(|name| std::env::var(name).ok()), "/readyz"),
    };
    let addr = addr.replace("0.0.0.0:", "127.0.0.1:");
    let ask = async {
        let mut c = TcpStream::connect(&addr).await?;
        let ask = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        c.write_all(ask.as_bytes()).await?;
        let mut answer = String::new();
        c.read_to_string(&mut answer).await?;
        std::io::Result::Ok(answer)
    };
    let answer = tokio::time::timeout(Duration::from_secs(4), ask).await??;
    if !answer.starts_with("HTTP/1.1 200") {
        let line = answer.lines().next().unwrap_or_default();
        return Err(refusal(
            Kind::Precondition,
            format!("{path} answered {line}"),
        ));
    }
    Ok(())
}
