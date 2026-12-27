//! The mails idp writes. Connects the small ports of the modules with the
//! mail server.

use std::sync::Arc;

use idp_core::account::{
    CODE_LENGTH, INVITATION_LENGTH, LINK_LENGTH, Late, Letter, News, OnMachine, Post, Site,
};
use idp_core::kernel::{Duration, Result, TenantId, Time, async_trait};
use idp_core::mail::Service;
use tokio::sync::RwLock;

use crate::sites::Sites;

/// How long a mail about an account is worth sending while the mail server is
/// away.
const NEWS_LENGTH: Duration = Duration::days(3);

#[derive(Clone)]
pub struct Letters {
    pub mails: Arc<Service>,
    pub sites: Sites,
    /// Held by whoever is sending in the background.
    pub sending: Arc<RwLock<()>>,
}

impl Letters {
    /// Sends what is due. It is tried again every minute (`Parts`).
    pub async fn deliver(&self, t: TenantId) {
        match self.mails.deliver(t).await {
            Ok(failed) => {
                for (subject, e) in failed {
                    tracing::error!(error = %e, subject, "a mail was not sent");
                }
            }
            Err(e) => tracing::error!(error = %e, "the waiting mails could not be read"),
        }
    }

    /// Lets a mail wait and sends it in the background: nobody waits for the
    /// mail server, and nobody can tell by the time whether there was a mail.
    async fn post(
        &self,
        t: TenantId,
        to: Vec<String>,
        (subject, text): (&str, &str),
        length: Duration,
    ) -> Result<()> {
        self.mails.post(t, to, (subject, text), length).await?;
        let me = self.clone();
        let sending = self.sending.clone().read_owned().await;
        tokio::spawn(async move {
            me.deliver(t).await;
            drop(sending);
        });
        Ok(())
    }

    /// Waits for what is on its way. A command would end before.
    pub async fn sent(&self) {
        drop(self.sending.write().await);
    }
}

/// What to do if it was somebody else. Every mail about a change ends so.
const NOT_YOU: &str = "If this was not you, sign in, remove what you do not know under Account, sign out all \
                       other browsers, and tell your administrator.\n";

/// Subject and text for what happened.
fn write(news: &News) -> (&'static str, String) {
    let (subject, text) = match news {
        News::TypingPauses(program) => {
            return (
                "Many wrong passwords came through a program",
                format!(
                    "Within an hour, 100 wrong passwords were typed in {program}. For now nobody can type one \
                     there; people sign in here instead, and nobody got in.\n\
                     \n\
                     Somebody may be guessing, or the program itself is not in good hands. If you do not know \
                     why, take away under Administration, Programs that passwords may be typed there.\n"
                ),
            );
        }
        News::PasswordRests => {
            return (
                    "Your password was switched off",
                    "Somebody entered a wrong password or code for your account 100 times in a row.\n\
                     \n\
                     To stop them, your password does not work any more, not even the right one.\n\
                     Browsers you have used before are not affected and can still sign in, and so can \
                     your passkeys. Signing in with a passkey switches the password on again.\n\
                     \n\
                     Otherwise ask your administrator to switch it on. Nobody got in.\n"
                        .to_owned(),
                );
        }
        News::NewBrowser {
            at,
            browser,
            address,
        } => (
            "Somebody signed in with a new browser",
            format!(
                "Your account was opened with a browser that it has not seen before:\n\n    \
                 {}\n    {} UTC\n    from the network address {address}",
                browser_name(browser),
                when(*at)
            ),
        ),
        News::NewPlace {
            program,
            at,
            browser,
            address,
        } => (
            "Somebody typed your password in a new place",
            format!(
                "Your address and password were typed in {program}, from a network that your account \
                 has not seen before:\n\n    {}\n    {} UTC\n    from the network address {address}",
                browser_name(browser),
                when(*at)
            ),
        ),
        News::PasswordChanged => (
            "Your password was changed",
            "Your account has a new password.".to_owned(),
        ),
        News::PasswordChangedIn(program) => (
            "Your password was changed",
            format!(
                "Your account has a new password. Somebody who is signed in to {program} set it there."
            ),
        ),
        News::MovedIn(program) => (
            "An account now belongs to yours",
            format!(
                "Your account in {program} is opened with this one from now on. The password that you had \
                 there is gone."
            ),
        ),
        News::MovesOut(program) => (
            "An account leaves yours",
            format!(
                "Your account in {program} gets a password of its own again. This one does not open it any \
                 more then, and signing out here does not end what goes on there."
            ),
        ),
        News::KeyMade(name) => (
            "A key was made for your account",
            format!(
                "The key \"{name}\" works in your place from now on, in the programs and with the limits that \
                 were chosen for it."
            ),
        ),
        News::KeyWidened(name) => (
            "A key may do more now",
            format!(
                "The key \"{name}\", which works in your place, may do more than before, or for longer."
            ),
        ),
        News::KeyRenewed(name) => (
            "A key has a new secret",
            format!(
                "The key \"{name}\", which works in your place, has a new secret. Whoever has the one before \
                 can use it for another day at most."
            ),
        ),
        News::AppConnected(name, host) => (
            "An app was connected with your account",
            format!(
                "The app from {host} works in your place from now on, in one program and with the limit that \
                 was chosen for it. Under Account it is called \"{name}\"."
            ),
        ),
        News::Answer(number, text) => {
            return (
                "An answer to what you reported",
                format!(
                    "There is an answer to your report #{number}:\n\n{text}\n\n\
                     Nobody reads replies to this mail. If something is still wrong, report it once more and \
                     name the number.\n"
                ),
            );
        }
        // Nothing has changed, so nothing about what to do if it was not you.
        // What it asks for and why are its own words, and not for a mail.
        News::KeyWishes(name) => {
            return (
                "An agent asks you for something",
                format!(
                    "\"{name}\", which works in your place, would like to do something that it may not do.\n\
                     \n\
                     Sign in and look under Account, Keys and agents. You can say yes or no there. As long as \
                     you say nothing, nothing changes.\n"
                ),
            );
        }
        News::AppCutOff(name) => {
            return (
                "The connection of an app was ended",
                format!(
                    "\"{name}\", an app that worked in your place, showed a secret that it had used before. \
                     Either something went wrong in the app, or somebody has a copy.\n\
                     \n\
                     To be safe the connection was ended. If you still use the app, connect it again. If you \
                     do not know it, tell your administrator.\n"
                ),
            );
        }
        News::PasswordRemoved => (
            "Your password was removed",
            "Your account has no password any more. You sign in with a passkey.".to_owned(),
        ),
        News::PasskeyAdded(name) => (
            "A passkey was added",
            format!("Your account can now be opened with the passkey \"{name}\"."),
        ),
        News::PasskeyRemoved(name) => (
            "A passkey was removed",
            format!("The passkey \"{name}\" does not open your account any more."),
        ),
        News::AppAdded => (
            "An authenticator app was added",
            "Your account now takes the codes of a new authenticator app.".to_owned(),
        ),
        News::AppRemoved => (
            "The authenticator app was removed",
            "Your account does not take the codes of your authenticator app any more.".to_owned(),
        ),
        News::Linked(what) => (
            "Another account opens yours",
            format!("{what} was linked to your account and can sign in to it."),
        ),
        News::Unlinked(what) => (
            "A linked account was removed",
            format!("{what} does not open your account any more."),
        ),
        News::RecoveryCodesNew => (
            "You have new recovery codes",
            "Your account has new recovery codes. The old ones do not work any more.".to_owned(),
        ),
        News::AdminRight(true) => (
            "You are an administrator now",
            "Your account may administer this service. For that it needs a passkey or an \
                 authenticator app."
                .to_owned(),
        ),
        News::AdminRight(false) => (
            "You are no administrator any more",
            "Your account may not administer this service any more.".to_owned(),
        ),
        News::RecoveryCodeUsed(left) => (
            "A recovery code was used",
            format!("Somebody signed in to your account with a recovery code. Codes left: {left}."),
        ),
        News::AddressAdded(email) => (
            "An address was added",
            format!("Your account can now also be opened with the address {email}."),
        ),
        News::AddressRemoved(email) => {
            return (
                "An address was removed",
                format!(
                    "The address {email} was removed from your account.\n\
                         \n\
                         If this was not you: go to the sign-in page, choose \"Cannot sign in?\" and enter \
                         {email}. If it was yours before the others, that works for 7 days. Then remove the \
                         addresses you do not know.\n"
                ),
            );
        }
        News::PrimaryAddress(email) => (
            "Your primary address was changed",
            format!("Programs now know you by the address {email}."),
        ),
        News::CameBack => (
            "Your account has a new password",
            "Somebody opened your account with a link that was sent by mail, and set a new \
                 password. All browsers are signed out, and linked accounts such as Google are \
                 not linked any more. Addresses that were added after the one that got the link \
                 are removed from the account."
                .to_owned(),
        ),
        News::ResetPlanned(at) => {
            return (
                "Your ways to sign in will be removed",
                format!(
                    "An administrator will take away your password, passkeys, app and recovery codes, \
                         because you lost them, and every address of the account but one. This happens after {} UTC. \
                         After that you set a new password with a link that is sent to that address.\n\
                         \n\
                         If you did not ask for it and can sign in, sign in and stop it under Account.\n",
                    when(*at)
                ),
            );
        }
        News::ResetStopped => (
            "Your ways to sign in stay",
            "The planned removal of your password, passkeys, app and recovery codes was stopped."
                .to_owned(),
        ),
        News::Reset => {
            return (
                    "Your ways to sign in were removed",
                    "Your old password, passkeys, app and recovery codes do not work any more, and only one \
                     address belongs to your account now. If nobody gave you a new password: go to the \
                     sign-in page, choose \"Cannot sign in?\" and enter that address.\n"
                        .to_owned(),
                );
        }
        News::OnMachine(what) => {
            let (subject, done) = match what {
                OnMachine::Link => (
                    "Emergency: a link to sign in was made",
                    "made a link that signs an administrator in without password or passkey. It works once, \
                     for 15 minutes",
                ),
                OnMachine::SignedOut => (
                    "Emergency: everybody was signed out",
                    "signed everybody out",
                ),
                OnMachine::SigningKeys => (
                    "Emergency: the signing keys were replaced",
                    "replaced the keys that programs check sign-ins with",
                ),
                OnMachine::Restored => (
                    "Emergency: idp was restored from a backup",
                    "restored idp from a backup. Everybody has to sign in again, and what was changed since the \
                     backup may be missing: look at your passkeys and addresses",
                ),
                OnMachine::SealingKey => (
                    "The sealing key was changed",
                    "changed the key that protects passwords and secrets in the database",
                ),
            };
            return (
                subject,
                format!(
                    "Somebody who has access to the machine idp runs on {done}.\n\n\
                     You get this mail because you are an administrator. If it was neither you nor somebody \
                     you know of, somebody else has access to the machine: act at once.\n"
                ),
            );
        }
        News::Writes(n, by_person) => {
            return (
                "Another instance of idp writes now",
                format!(
                    "Instance {n} of idp answers people now{}.\n\nThe other one has to be made its copy again: \
                     follow.sh there (docu/deployment.md, \"A second instance\"). Until then there is one machine \
                     only.\n",
                    if *by_person {
                        ". Somebody who has access to the machine wanted it so"
                    } else {
                        ", because the other one was gone. Nobody had to do anything, and nothing that was \
                         confirmed is lost"
                    }
                ),
            );
        }
        News::Alone(n) => {
            return (
                "idp has no copy at the moment",
                format!(
                    "Instance {n} of idp goes on alone: the other one does not answer. People notice nothing, but \
                     if this machine breaks now, what is changed from now on is lost.\n\nWhen the other one is \
                     back, it follows by itself. See Administration, Health.\n"
                ),
            );
        }
        News::Late(what, since) => {
            let (subject, what) = match what {
                Late::Backup => ("The backup is late", "a backup"),
                Late::Journal => ("The journal is late", "the journal, the copy of the log"),
                Late::Disk => {
                    return (
                        "The disk of idp is nearly full",
                        "The disk on which idp and its backups lie is more than 85 % full. Once it is full, nobody can \
                         sign in any more. Make room now, while everything still runs.\n\n\
                         See Administration, Health.\n"
                            .to_owned(),
                    );
                }
                Late::Copy => {
                    return (
                        "The second instance of idp is still missing",
                        "There is still one machine only. What was changed since the other one is gone would be \
                         lost with it.\n\nSee Administration, Health, and `idp instance status` on both machines.\n"
                            .to_owned(),
                    );
                }
                Late::Witness => {
                    return (
                        "The witness of idp does not answer",
                        "Two instances and a witness decide who writes. Without the witness no instance takes over \
                         by itself, and the one that writes closes if it loses the other one as well.\n\n\
                         See Administration, Health.\n"
                            .to_owned(),
                    );
                }
                Late::Stranger => {
                    return (
                        "Somebody wanted to be the other instance of idp",
                        "Somebody in your network came to the port between the two instances with a key that is not \
                         known, and was refused. If you have just made a new key for one of them: its certificate is \
                         missing at the other one. Otherwise find out who it was; the log of the service says \
                         when.\n"
                            .to_owned(),
                    );
                }
            };
            let since = since.map_or(String::new(), |at| {
                format!(
                    " since {} {:02}:{:02} UTC",
                    at.date(),
                    at.hour(),
                    at.minute()
                )
            });
            return (
                subject,
                format!(
                    "idp could not write {what}{since}. If the machine breaks now, what was changed since is \
                     lost.\n\nSee Administration, Health, and the log of the service: is the disk full, or the \
                     folder gone?\n"
                ),
            );
        }
        News::Leaving => {
            return (
                    "Your account was removed",
                    "Nobody can sign in with your account any more. After 30 days it is gone for good. Until \
                     then an administrator can bring it back; ask them if this was not meant to happen.\n"
                        .to_owned(),
                );
        }
    };
    (subject, format!("{text}\n\n{NOT_YOU}"))
}

/// What a mail calls a browser, e.g. "Firefox on Windows". It says itself what
/// it is, so only these words get into a mail. The page does the same
/// (webui/src/lib/account/browser.ts).
fn browser_name(agent: &str) -> String {
    // The order matters: Edge and Opera also say Chrome, Chrome also Safari.
    let browsers = [
        (&["Edg/", "EdgA/"][..], "Edge"),
        (&["OPR/"], "Opera"),
        (&["Firefox/", "FxiOS/"], "Firefox"),
        (&["Chrome/", "CriOS/"], "Chrome"),
        (&["Safari/"], "Safari"),
    ];
    let systems = [
        (&["iPhone", "iPad"][..], "iOS"),
        (&["Android"], "Android"),
        (&["Windows"], "Windows"),
        (&["Mac OS X"], "macOS"),
        (&["Linux"], "Linux"),
    ];
    let find = |list: &[(&[&str], &'static str)]| {
        let found = list
            .iter()
            .find(|(says, _)| says.iter().any(|s| agent.contains(s)));
        found.map(|(_, name)| *name)
    };
    match (find(&browsers), find(&systems)) {
        (Some(browser), Some(system)) => format!("{browser} on {system}"),
        (Some(one), None) | (None, Some(one)) => one.to_owned(),
        (None, None) => "a browser of an unknown kind".to_owned(),
    }
}

/// To the minute, e.g. "2026-12-25 18:30".
fn when(t: Time) -> String {
    let (h, m) = (t.hour(), t.minute());
    format!("{} {h:02}:{m:02}", t.date())
}

#[async_trait]
impl Post for Letters {
    async fn tell(&self, t: TenantId, to: Vec<String>, news: News) {
        let (subject, mut text) = write(&news);
        if matches!(news, News::NewBrowser { .. } | News::NewPlace { .. }) {
            // Without the address of the page the mail is still worth sending.
            match self.sites.origin_of(t).await {
                Ok(site) => text.push_str(&format!("\nYour browsers: {site}/account#browsers\n")),
                Err(e) => tracing::error!(error = %e, "a mail goes out without its link"),
            }
        }
        if let Err(e) = self.post(t, to, (subject, &text), NEWS_LENGTH).await {
            tracing::error!(error = %e, subject, "a mail was not written");
        }
    }

    async fn ready(&self) -> Result<()> {
        self.mails.ready().await
    }

    async fn send(&self, site: &Site, to: &str, letter: Letter) -> Result<()> {
        let name = &site.name;
        let (subject, text, length) = match letter {
            Letter::Invitation(link) => (
                format!("Your invitation to {name}"),
                format!(
                    "You are invited to open an account at {name}. This link is for you alone and works \
                     for 14 days:\n\n{link}\n\n\
                     If you do not expect this, ignore it: there is no account until you open one.\n"
                ),
                INVITATION_LENGTH,
            ),
            Letter::Code(code) => (
                format!("{} {} is your code for {name}", &code[..4], &code[4..]),
                format!(
                    "Your code for {name}:\n\n    {} {}\n\n\
                     It works for 10 minutes, on the page where you asked for it. Nobody at {name} will \
                     ever ask you for it.\n\
                     If you did not ask for it, ignore this mail.\n",
                    &code[..4],
                    &code[4..]
                ),
                CODE_LENGTH,
            ),
            Letter::WayBack(link) => (
                format!("Your way back to {name}"),
                format!(
                    "With this link you set a new password for your account at {name}. It works once, for \
                     an hour:\n\n{link}\n\n\
                     If you did not ask for it, ignore this mail: nothing has changed.\n"
                ),
                LINK_LENGTH,
            ),
            Letter::NoWayBack(why) => (
                format!("About your account at {name}"),
                format!(
                    "Somebody asked for a link to set a new password for your account at {name}. There is \
                     none: {why}.\n\n\
                     If that was not you, ignore this mail: nothing has changed.\n"
                ),
                LINK_LENGTH,
            ),
        };
        let to = vec![to.to_owned()];
        self.post(site.tenant, to, (&subject, &text), length).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_have_names() {
        for (agent, name) in [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/149.0.0.0 Safari/537.36 Edg/149.0.0.0",
                "Edge on Windows",
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64; rv:152.0) Gecko/20100101 Firefox/152.0",
                "Firefox on Linux",
            ),
            (
                "Visit https://evil.example.test now",
                "a browser of an unknown kind",
            ),
        ] {
            assert_eq!(browser_name(agent), name);
        }
    }
}
