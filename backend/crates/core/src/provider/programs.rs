//! What an admin does with programs.

use super::Service;
use super::client::{Access, Client, Known, New, Proof, Secret, Settings};
use crate::kernel::{Error, Kind, Note, Origin, Result, TenantId, Uuid, refusal};

impl Service {
    /// All programs by name.
    pub async fn programs(&self, t: TenantId) -> Result<Vec<Client>> {
        self.store.clients(t).await
    }

    pub async fn program(&self, t: TenantId, id: &str) -> Result<Client> {
        self.named(t, id).await
    }

    /// How many accounts are connected with it, and how many it still has by
    /// itself, if it says so.
    pub async fn connected(&self, t: TenantId, id: &str) -> Result<(i64, Option<i64>)> {
        self.store.connected(t, id).await
    }

    /// The program, if nobody changed it since it was read.
    async fn unchanged(&self, t: TenantId, (id, version): (&str, i64)) -> Result<Client> {
        let client = self.named(t, id).await?;
        if client.data().version != version {
            return Err(refusal(
                Kind::Conflict,
                "this program was changed in the meantime; load it again",
            ));
        }
        Ok(client)
    }

    /// Changes the settings of a program. What is on the way to an address
    /// that is gone does not arrive.
    pub async fn change(
        &self,
        t: TenantId,
        origin: &Origin,
        read: (&str, i64),
        new: Settings,
    ) -> Result<()> {
        let mut client = self.unchanged(t, read).await?;
        let before = describe(&client);
        client.change(new)?;
        let mut note = self.note(origin, "client.change", &client);
        (note.before, note.after) = (Some(before), Some(describe(&client)));
        self.store.save_client(&client, &note).await
    }

    /// Says who may use a program. Whoever may not any more is out at once.
    pub async fn set_access(
        &self,
        t: TenantId,
        origin: &Origin,
        read: (&str, i64),
        access: Access,
    ) -> Result<()> {
        let mut client = self.unchanged(t, read).await?;
        let before = who(&client);
        client.set_access(access);
        let mut note = self.note(origin, "client.set_access", &client);
        (note.before, note.after) = (Some(before), Some(who(&client)));
        self.store.save_client(&client, &note).await
    }

    /// Adds a program and returns its secret, which nobody can read again.
    /// `key` is the public half of a program that signs.
    pub async fn create(
        &self,
        t: TenantId,
        origin: &Origin,
        new: New,
        key: Option<&str>,
    ) -> Result<(Client, Option<String>)> {
        let (secret, shown) = match new.proof {
            Proof::Nothing => (None, None),
            proof => {
                let (secret, shown) = self.new_secret(proof, key)?;
                (Some(secret), shown)
            }
        };
        let client = Client::new(t, new, secret, (self.now)())?;
        let mut note = self.note(origin, "client.create", &client);
        note.after = Some(describe(&client));
        self.store.insert_client(&client, &note).await?;
        Ok((client, shown))
    }

    /// Gives a program another secret or key. The one before stays valid until
    /// the next change.
    pub async fn add_secret(
        &self,
        t: TenantId,
        origin: &Origin,
        id: &str,
        key: Option<&str>,
    ) -> Result<Option<String>> {
        let mut client = self.named(t, id).await?;
        let (secret, shown) = self.new_secret(client.data().proof, key)?;
        client.add_secret(secret)?;
        let note = self.note(origin, "client.add_secret", &client);
        self.store.save_client(&client, &note).await?;
        Ok(shown)
    }

    /// Lets somebody use a program.
    pub async fn allow(&self, t: TenantId, origin: &Origin, id: &str, who: Uuid) -> Result<()> {
        let mut client = self.named(t, id).await?;
        client.allow(who)?;
        let mut note = self.note(origin, "client.allow", &client);
        note.after = Some(format!("account:{who}"));
        self.store.save_client(&client, &note).await
    }

    /// Takes that back; whoever is signed in there is out at once.
    pub async fn forbid(&self, t: TenantId, origin: &Origin, id: &str, who: Uuid) -> Result<()> {
        let mut client = self.named(t, id).await?;
        client.forbid(who)?;
        let mut note = self.note(origin, "client.forbid", &client);
        note.before = Some(format!("account:{who}"));
        self.store.save_client(&client, &note).await
    }

    pub async fn remove(&self, t: TenantId, origin: &Origin, id: &str) -> Result<()> {
        let client = self.named(t, id).await?;
        let mut note = self.note(origin, "client.remove", &client);
        note.before = Some(describe(&client));
        self.store.remove_client(t, id, &note).await
    }

    /// Drops what is over. Runs once a minute.
    pub async fn tidy(&self, t: TenantId) -> Result<()> {
        self.store.tidy(t, (self.now)()).await
    }

    async fn named(&self, t: TenantId, id: &str) -> Result<Client> {
        self.store.client(t, id).await?.ok_or_else(|| missing(id))
    }

    fn new_secret(&self, proof: Proof, key: Option<&str>) -> Result<(Secret, Option<String>)> {
        let (known, shown) = match (proof, key) {
            (Proof::Secret, None) => {
                let secret = self.secrets.new_token();
                (Known::Hash(self.secrets.hash(&secret)), Some(secret))
            }
            (Proof::Key, Some(key)) => (Known::Key(self.signer.read_key(key)?), None),
            (Proof::Key, None) => {
                return Err(refusal(Kind::Invalid, "the public key is missing"));
            }
            _ => {
                return Err(refusal(
                    Kind::Precondition,
                    "this program does not prove itself that way",
                ));
            }
        };
        let secret = Secret {
            id: (self.new_id)(),
            known,
            created_at: (self.now)(),
        };
        Ok((secret, shown))
    }

    fn note(&self, origin: &Origin, action: &'static str, client: &Client) -> Note {
        origin.note((self.now)(), action, "client", &client.data().id)
    }
}

/// Settings of a program for the log: what decides over its safety.
fn describe(c: &Client) -> String {
    let c = c.data();
    format!(
        "redirects {}; after logout {}; back-channel logout {}; {}; {:?}; {:?}{}{}{}",
        c.redirects.join(" "),
        c.after_logout.join(" "),
        c.backchannel_logout.as_deref().unwrap_or("no"),
        if c.everybody { "everybody" } else { "assigned" },
        c.proof,
        c.algorithm,
        if c.pkce_optional {
            "; without PKCE"
        } else {
            ""
        },
        if c.may_type { "; takes passwords" } else { "" },
        if c.may_move { "; brings accounts" } else { "" },
    )
}

/// Who may use it, for the log.
fn who(c: &Client) -> String {
    let c = c.data();
    if c.everybody {
        return "everybody".to_owned();
    }
    let people = c.allowed.iter().map(|id| format!("account:{id}"));
    let groups = c.groups.iter().map(|id| format!("group:{id}"));
    let all: Vec<String> = groups.chain(people).collect();
    if all.is_empty() {
        "nobody".to_owned()
    } else {
        all.join(" ")
    }
}

fn missing(id: &str) -> Error {
    refusal(
        Kind::NotFound,
        format!("there is no program with the id {id:?}"),
    )
}
