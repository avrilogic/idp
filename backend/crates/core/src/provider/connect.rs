//! Programs connect themselves: the keys that administrators make for it, and
//! what a program gets for one (specs/012-pairing/contracts/http.md).

use super::asking::{Asking, code_of, is_at, nobody_waits, too_many};
use super::client::{Client, Known, New, Proof, Secret, Settings};
use super::pairing::{MAX_OPEN, NewPairing, Pairing, Registration, id_from};
use super::{Failure, Problem, Service, Site, problem};
use crate::kernel::{
    Algorithm, By, Duration, Kind, Note, Origin, Result, TenantId, Time, Uuid, refusal,
};

/// What every pairing key begins with, so that one is recognised where it does
/// not belong.
const PREFIX: &str = "idpp_";
/// How far a program's clock may be off.
const PROOF_LENGTH: Duration = Duration::minutes(1);
/// So many programs of one name.
const SAME_NAME: usize = 50;
/// So often it looks again who waits, if that changes meanwhile.
const TRIES: usize = 5;

/// A program that asks to be connected.
#[derive(Debug)]
pub struct Knock<'a> {
    /// The address that it asked, whole.
    pub at: &'a str,
    /// What it signed for this request.
    pub proof: &'a str,
    pub pairing: Option<&'a str>,
    /// The network address it comes from, for the log.
    pub from: &'a str,
}

/// What becomes of a program that asks to be connected.
#[derive(Debug)]
pub enum Registered {
    Connected(Box<Client>),
    /// For an administrator.
    Waits(Box<Asking>),
}

impl Service {
    /// Makes a pairing key and returns it. Nobody can read it again.
    pub async fn new_pairing(
        &self,
        t: TenantId,
        origin: &Origin,
        new: NewPairing,
    ) -> Result<(Pairing, String)> {
        let now = (self.now)();
        let renewed = match &new.renews {
            Some(id) => Some(self.program(t, id).await?),
            None => None,
        };
        if self.open_pairings(t).await?.len() >= MAX_OPEN {
            let text = "20 keys are open; withdraw one that is not needed";
            return Err(refusal(Kind::Exhausted, text));
        }
        let key = format!("{PREFIX}{}", self.secrets.new_token());
        let id = (t, (self.new_id)(), self.secrets.hash(&key));
        let pairing = Pairing::new(id, new, renewed.as_ref(), origin.by, now)?;
        let mut note = note(origin, now, "pairing.make", &pairing);
        let d = pairing.data();
        let what = match &d.renews {
            Some(client) => format!("client:{client}"),
            None => "a new program".to_owned(),
        };
        note.after = Some(match d.host.as_str() {
            "" => what,
            host => format!("{what} at {host}"),
        });
        self.store.add_pairing(&pairing, &note).await?;
        Ok((pairing, key))
    }

    /// Those that are open.
    pub async fn open_pairings(&self, t: TenantId) -> Result<Vec<Pairing>> {
        let now = (self.now)();
        let mut all = self.store.pairings(t).await?;
        all.retain(|p| p.is_open(now));
        Ok(all)
    }

    pub async fn pairing(&self, t: TenantId, id: Uuid) -> Result<Pairing> {
        let found = self.store.pairing(t, id).await?;
        found.ok_or_else(|| refusal(Kind::NotFound, "this key is not there any more"))
    }

    pub async fn withdraw_pairing(&self, t: TenantId, origin: &Origin, id: Uuid) -> Result<()> {
        let mut pairing = self.pairing(t, id).await?;
        let now = (self.now)();
        pairing.withdraw(now)?;
        let note = note(origin, now, "pairing.withdraw", &pairing);
        self.store.save_pairing(&pairing, &note).await
    }

    /// Adds a program that brings a pairing key, or gives one a new key. Whoever
    /// is known by their key gets the same answer again, and nothing changes: an
    /// answer may get lost. Without a pairing key a program waits until an
    /// administrator says yes, if programs may ask.
    pub async fn register(
        &self,
        site: &Site,
        knock: &Knock<'_>,
        mut told: Registration,
    ) -> std::result::Result<Registered, Failure> {
        let t = site.tenant;
        let now = (self.now)();
        let (key, once) = self.proven(knock, now)?;
        let known = match &told.client {
            // The hosts of an outpost all have its key, so here the name decides.
            Some(id) => self
                .store
                .client(t, id)
                .await?
                .filter(|c| self.has(c, &key)),
            None => self.store.client_with_key(t, &key).await?,
        };
        if let Some(known) = known {
            self.first_time(t, &once, now).await?;
            return Ok(Registered::Connected(known.into()));
        }
        let not_open = || problem("invalid_token", "the pairing key is not open");
        if told.client.is_some() {
            return Err(problem("invalid_token", "no program has this key").into());
        }
        let Some(pairing) = knock.pairing else {
            return self.ask(site, (&key, &once), knock.from, told).await;
        };
        let hash = self.secrets.hash(pairing);
        // Up to here nothing was written: anybody can make keys and sign with them.
        let found = self.store.pairing_with_key(t, &hash).await?;
        let mut pairing = found.ok_or_else(not_open)?;
        self.first_time(t, &once, now).await?;
        let origin = Origin::new(By::Stranger, knock.from);
        if !pairing.is_open(now) {
            self.refused(&mut pairing, &origin, "not open").await?;
            return Err(not_open().into());
        }
        self.brings_its_key(&told, &key)?;
        let host = told.check()?;
        if !pairing.is_for(&host) {
            self.refused(&mut pairing, &origin, "another host").await?;
            let text = "the pairing key was made for another host";
            return Err(problem("other_host", text).into());
        }
        let secret = Secret {
            id: (self.new_id)(),
            known: Known::Key(key.clone()),
            created_at: now,
        };
        let done = match pairing.data().renews.clone() {
            Some(id) => self.renew(&mut pairing, &origin, &id, secret, told).await,
            None => self.join(&mut pairing, &origin, secret, (told, host)).await,
        };
        match done {
            // Of two at once with the same pairing key the first has won. It may
            // have been the same program.
            Err(e) if matches!(e.kind(), Some(Kind::Conflict | Kind::NotFound)) => {
                let known = self.store.client_with_key(t, &key).await?;
                let known = known.ok_or_else(not_open)?;
                Ok(Registered::Connected(known.into()))
            }
            Err(e) if e.kind() == Some(Kind::Invalid) => {
                let text = "the program would have more than 20 addresses";
                Err(problem("invalid_redirect_uri", text).into())
            }
            Err(e) if e.kind() == Some(Kind::Exhausted) => {
                let text = "there are too many programs of this name";
                Err(problem("invalid_client_metadata", text).into())
            }
            done => Ok(Registered::Connected(done?.into())),
        }
    }

    /// A program without a pairing key. The same one gets the same code again as
    /// long as it says the same.
    async fn ask(
        &self,
        site: &Site,
        (key, once): (&str, &[u8]),
        from: &str,
        mut told: Registration,
    ) -> std::result::Result<Registered, Failure> {
        let (t, now) = (site.tenant, (self.now)());
        if !site.may_ask {
            let text = "programs connect with a pairing key here";
            return Err(problem("invalid_token", text).into());
        }
        self.brings_its_key(&told, key)?;
        let host = told.check()?;
        let mut first = true;
        for _ in 0..TRIES {
            let all = self.store.askings(t, now).await?;
            let mine = all.iter().find(|a| a.data().key == key).cloned();
            if mine.is_none() {
                // Whoever was connected in between does not wait any more.
                if let Some(known) = self.store.client_with_key(t, key).await? {
                    return Ok(Registered::Connected(known.into()));
                }
                Asking::room(&all, from)?;
            }
            // Up to here nothing was written.
            if std::mem::take(&mut first) {
                self.first_time(t, once, now).await?;
            }
            let code = self.secrets.new_code();
            let told = (told.clone(), host.clone());
            let (asking, done) = match mine {
                Some(a) if a.data().refused_at.is_some() => {
                    let text = "an administrator of idp said no";
                    return Err(problem("access_denied", text).into());
                }
                Some(a) if a.says(&told.0) => return Ok(Registered::Waits(a.into())),
                Some(mut a) => {
                    a.say(code, told.0, told.1);
                    let done = self.store.save_asking(&a, None).await;
                    (a, done)
                }
                None => {
                    let a = Asking::new((t, (self.new_id)(), key), code, told, from, now);
                    let origin = Origin::new(By::Stranger, from);
                    let mut note = asked(&origin, now, "asking.begin", &a);
                    note.after = Some(format!("{} at {}", a.name(), a.data().host));
                    let done = self.store.add_asking(&a, all.len(), &note).await;
                    (a, done)
                }
            };
            match done {
                Err(e) if e.kind() == Some(Kind::Conflict) => {}
                done => return Ok(done.map(|()| Registered::Waits(asking.into()))?),
            }
        }
        Err(too_many().into())
    }

    /// The key in a registration is the one that signed the request.
    fn brings_its_key(&self, told: &Registration, key: &str) -> std::result::Result<(), Problem> {
        let own = match &told.keys[..] {
            [one] => self.signer.plain_key(one).ok(),
            _ => None,
        };
        match own.as_deref() == Some(key) {
            true => Ok(()),
            false => Err(problem(
                "invalid_client_metadata",
                "jwks: one public key, EC on P-256, the one that signed the proof",
            )),
        }
    }

    /// The programs that wait for an administrator, the last first.
    pub async fn waiting_programs(&self, t: TenantId) -> Result<Vec<Asking>> {
        let now = (self.now)();
        let mut all = self.store.askings(t, now).await?;
        all.retain(|a| a.is_waiting(now));
        Ok(all)
    }

    /// The program that waits with this code, and those that are at its address
    /// already.
    pub async fn look_at_code(&self, t: TenantId, typed: &str) -> Result<(Asking, Vec<Client>)> {
        let code = code_of(typed).ok_or_else(nobody_waits)?;
        let mut all = self.waiting_programs(t).await?.into_iter();
        let asking = all.find(|a| a.data().code == code);
        let asking = asking.ok_or_else(nobody_waits)?;
        let mut there = self.programs(t).await?;
        there.retain(|c| is_at(&c.data().redirects, &asking.data().host));
        Ok((asking, there))
    }

    /// Connects the program that waits with this code: as a new one under `name`,
    /// or under the name that it says, or in place of one that is there already.
    /// A second one at the same address would be a way in beside the first (T47).
    pub async fn approve(
        &self,
        t: TenantId,
        origin: &Origin,
        typed: &str,
        name: &str,
        renews: Option<&str>,
    ) -> Result<Client> {
        let (asking, there) = self.look_at_code(t, typed).await?;
        let now = (self.now)();
        let a = asking.data();
        let secret = Secret {
            id: (self.new_id)(),
            known: Known::Key(a.key.clone()),
            created_at: now,
        };
        let note = |action, client: &Client| {
            let mut note = origin.note(now, action, "client", &client.data().id);
            let redirects = client.data().redirects.join(" ");
            note.after = Some(format!(
                "asking:{} from {}; redirects {redirects}",
                a.id, a.from
            ));
            note
        };
        let changed = "a program is at this address already; connect that one anew, or refuse";
        let Some(id) = renews else {
            if !there.is_empty() {
                return Err(refusal(Kind::Precondition, changed));
            }
            let new = Newcomer {
                tenant: t,
                name,
                told: &a.told,
                host: &a.host,
                secret,
            };
            for n in 1..=SAME_NAME {
                let client = new.client(n, now)?;
                let note = note("client.approve", &client);
                match self.store.approve(&asking, &client, false, &note).await {
                    Err(e) if e.kind() == Some(Kind::Exists) => {}
                    done => return done.map(|()| client),
                }
            }
            return Err(too_many_of_one_name());
        };
        let client = there.into_iter().find(|c| c.data().id == id);
        let mut client = client.ok_or_else(|| {
            let text = "this program is not at the address of the one that asks";
            refusal(Kind::Precondition, text)
        })?;
        client.renew(secret, a.told.clone())?;
        let note = note("client.approve_anew", &client);
        self.store.approve(&asking, &client, true, &note).await?;
        Ok(client)
    }

    /// Says no. The program hears it and does not ask by itself any more.
    pub async fn refuse(&self, t: TenantId, origin: &Origin, id: Uuid) -> Result<()> {
        let all = self.waiting_programs(t).await?;
        let mut asking = all
            .into_iter()
            .find(|a| a.data().id == id)
            .ok_or_else(|| refusal(Kind::NotFound, "this program does not wait any more"))?;
        let now = (self.now)();
        asking.refuse(now)?;
        let mut note = asked(origin, now, "asking.refuse", &asking);
        note.before = Some(format!("{} at {}", asking.name(), asking.data().host));
        self.store.save_asking(&asking, Some(&note)).await
    }

    fn has(&self, client: &Client, key: &str) -> bool {
        let mut all = client.data().secrets.iter();
        all.any(|s| match &s.known {
            Known::Key(own) => self.signer.plain_key(own).is_ok_and(|own| own == key),
            Known::Hash(_) => false,
        })
    }

    /// The key that signed this very request, just now, and by what the proof is
    /// known again.
    pub fn proven(
        &self,
        knock: &Knock<'_>,
        now: Time,
    ) -> std::result::Result<(String, Vec<u8>), Problem> {
        let wrong = |text| problem("invalid_dpop_proof", text);
        let p = self.signer.read_proof(knock.proof).ok_or(wrong(
            "the DPoP header holds no proof that is signed by an EC key on P-256",
        ))?;
        if p.method != "POST" || p.address != knock.at || p.id.is_empty() {
            return Err(wrong("the proof is for another request"));
        }
        let age = now.unix_timestamp().abs_diff(p.made_at);
        if age > PROOF_LENGTH.whole_seconds().unsigned_abs() {
            return Err(wrong("the proof is too old, or the clocks differ"));
        }
        let once = self.secrets.hash(&format!("{} {}", p.key, p.id));
        Ok((p.key, once))
    }

    /// Refuses a proof that was there before.
    pub async fn first_time(
        &self,
        t: TenantId,
        once: &[u8],
        now: Time,
    ) -> std::result::Result<(), Failure> {
        let until = now + PROOF_LENGTH * 2;
        match self.store.first_time(t, once, until).await? {
            true => Ok(()),
            false => Err(problem("invalid_dpop_proof", "the proof was used before").into()),
        }
    }

    async fn refused(&self, p: &mut Pairing, origin: &Origin, why: &str) -> Result<()> {
        let now = (self.now)();
        if !p.refused(now) {
            return Ok(());
        }
        let mut note = note(origin, now, "pairing.refused", p);
        note.after = Some(why.to_owned());
        match self.store.save_pairing(p, &note).await {
            // It has become something else in between: that is noted already.
            Err(e) if e.kind() == Some(Kind::Conflict) => Ok(()),
            done => done,
        }
    }

    async fn renew(
        &self,
        pairing: &mut Pairing,
        origin: &Origin,
        id: &str,
        secret: Secret,
        told: Registration,
    ) -> Result<Client> {
        let mut client = self.program(pairing.data().tenant, id).await?;
        client.renew(secret, told)?;
        let now = (self.now)();
        pairing.used(id, now);
        let note = connected(origin, now, "client.renew", &client, pairing);
        self.store.connect(pairing, &client, &note).await?;
        Ok(client)
    }

    async fn join(
        &self,
        pairing: &mut Pairing,
        origin: &Origin,
        secret: Secret,
        (told, host): (Registration, String),
    ) -> Result<Client> {
        let now = (self.now)();
        let name = pairing.data().name.clone();
        let new = Newcomer {
            tenant: pairing.data().tenant,
            name: &name,
            told: &told,
            host: &host,
            secret,
        };
        for n in 1..=SAME_NAME {
            let client = new.client(n, now)?;
            pairing.used(&client.data().id, now);
            let note = connected(origin, now, "client.connect", &client, pairing);
            match self.store.connect(pairing, &client, &note).await {
                Err(e) if e.kind() == Some(Kind::Exists) => {}
                done => return done.map(|()| client),
            }
        }
        Err(too_many_of_one_name())
    }
}

/// A program that is added because it connects itself.
struct Newcomer<'a> {
    tenant: TenantId,
    /// What an administrator calls it, or empty: as it calls itself.
    name: &'a str,
    told: &'a Registration,
    host: &'a str,
    secret: Secret,
}

impl Newcomer<'_> {
    /// The `n`th try to find an id for it.
    fn client(&self, n: usize, now: Time) -> Result<Client> {
        let told = self.told;
        let (own, software) = (told.name.as_str(), told.software.id.as_str());
        let names = [self.name, own, software, self.host];
        let name = names.into_iter().find(|n| !n.trim().is_empty());
        let ids = [self.name, software, own, self.host].map(id_from);
        let id = ids.into_iter().find(|id| !id.is_empty());
        let id = id.unwrap_or_else(|| "program".to_owned());
        let new = New {
            id: match n {
                1 => id,
                n => format!("{id}-{n}"),
            },
            settings: Settings {
                name: name.unwrap_or_default().to_owned(),
                icon: String::new(),
                redirects: told.redirects.clone(),
                after_logout: told.after_logout.clone(),
                backchannel_logout: told.backchannel_logout.clone(),
                algorithm: Algorithm::Es256,
                pkce_optional: false,
                may_type: false,
                may_move: false,
            },
            proof: Proof::Key,
            // Connected, and open to nobody.
            everybody: false,
        };
        let mut client = Client::new(self.tenant, new, Some(self.secret.clone()), now)?;
        client.connected(told.software.clone(), now);
        Ok(client)
    }
}

fn too_many_of_one_name() -> crate::kernel::Error {
    let text = "there are too many programs of this name";
    refusal(Kind::Exhausted, text)
}

fn asked(origin: &Origin, now: Time, action: &'static str, a: &Asking) -> Note {
    origin.note(now, action, "asking", a.data().id)
}

fn note(origin: &Origin, now: Time, action: &'static str, p: &Pairing) -> Note {
    origin.note(now, action, "pairing", p.data().id)
}

/// The program did it, by the key of somebody who stands there too.
fn connected(
    origin: &Origin,
    now: Time,
    action: &'static str,
    client: &Client,
    p: &Pairing,
) -> Note {
    let mut note = origin.note(now, action, "client", &client.data().id);
    let whose = match p.data().made_by {
        By::Person(id) => format!("account:{id}"),
        _ => "the command line".to_owned(),
    };
    note.after = Some(format!(
        "pairing:{} of {whose}; redirects {}",
        p.data().id,
        client.data().redirects.join(" ")
    ));
    note
}
