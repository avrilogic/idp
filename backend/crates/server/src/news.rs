//! The words of all news about accounts: what stands in the list in idp, and
//! what in the mail. Who hears of it, and on which way, is not said here
//! (`letters.rs`).

use idp_core::account::{Late, News, OnMachine};
use idp_core::kernel::Time;
use idp_core::mail;
use idp_core::notification::{self, Kind};

use crate::now;
use crate::paper::{Block, Head, Paper};

/// News in words.
pub struct Sheet {
    kind: Kind,
    event: Option<String>,
    title: String,
    /// The first sentence of the mail, and all that the list says.
    text: String,
    /// If the list says something else.
    brief: Option<String>,
    more: Vec<Block>,
    /// The page that it is about, and what a button says that leads there.
    page: (&'static str, &'static str),
    /// Whether somebody else may have done it.
    not_you: bool,
}

const ACCOUNT: (&str, &str) = ("/account", "Open your account");
const BROWSERS: (&str, &str) = ("/account#browsers", "Look at your browsers");
const WAYS: (&str, &str) = ("/account#ways", "Look at how you sign in");
const ADDRESSES: (&str, &str) = ("/account#me", "Look at your addresses");
const KEYS: (&str, &str) = ("/account#keys", "Look at your keys and apps");
const WHERE_TO: (&str, &str) = ("/account/notifications", "See what goes where");
const HEALTH: (&str, &str) = ("/admin/health", "Open Administration, Health");
const PROGRAMS: (&str, &str) = ("/admin/programs", "Open Administration, Programs");
const LOG: (&str, &str) = ("/admin/log", "Open the log");

impl Sheet {
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// For the list.
    pub fn entry(&self) -> notification::News {
        notification::News {
            kind: self.kind,
            event: self.event.clone(),
            title: self.title.clone(),
            text: self.brief.as_ref().unwrap_or(&self.text).clone(),
            target: self.page.0.to_owned(),
        }
    }

    /// The name of its event, if several processes may notice it.
    pub fn name(&self) -> Option<&str> {
        self.event.as_deref()
    }

    /// For a mail that tells it with other things. What to do about it goes
    /// along: this may be the only mail that says it.
    pub fn thing(&self) -> mail::Thing {
        let more = self.more.iter().filter_map(|b| match b {
            Block::Text(text) => Some(text.clone()),
            Block::Warn(lead, text) => Some(format!("{lead} {text}")),
            _ => None,
        });
        let mut lines = vec![self.brief.as_ref().unwrap_or(&self.text).clone()];
        lines.extend(more);
        mail::Thing {
            title: self.title.clone(),
            text: lines.join("\n"),
            at: now(),
        }
    }

    /// The mail that tells it alone.
    pub fn paper(self) -> Paper {
        let mut blocks = vec![Block::Text(self.text)];
        blocks.extend(self.more);
        blocks.push(Block::Button(self.page.1, self.page.0.to_owned()));
        if self.not_you {
            let what = "Sign out all other browsers under Account, remove what you do not know there, and tell \
                        your administrator.";
            blocks.push(Block::Warn("Was it not you?", what.to_owned()));
        }
        let foot = match self.kind {
            Kind::Account | Kind::SignIn => {
                "This mail always comes, because it guards your account."
            }
            Kind::Machine => {
                "You get this mail because you are an administrator. It always comes, because it guards the service."
            }
            Kind::Stands | Kind::Writes => "You get this mail because you are an administrator.",
            Kind::Keys | Kind::Asks | Kind::Answers => "",
        };
        Paper {
            subject: self.title.clone(),
            head: Head::Title(self.title, String::new()),
            blocks,
            foot: foot.to_owned(),
            choose: self.kind.is_free(),
        }
    }

    fn new(
        kind: Kind,
        title: &str,
        text: impl Into<String>,
        page: (&'static str, &'static str),
    ) -> Sheet {
        Sheet {
            kind,
            event: None,
            title: title.to_owned(),
            text: text.into(),
            brief: None,
            more: vec![],
            page,
            not_you: matches!(kind, Kind::Account | Kind::SignIn | Kind::Keys),
        }
    }

    fn more(self, text: &str) -> Sheet {
        self.block(Block::Text(text.to_owned()))
    }

    fn block(mut self, block: Block) -> Sheet {
        self.more.push(block);
        self
    }

    fn brief(self, brief: String) -> Sheet {
        Sheet {
            brief: Some(brief),
            ..self
        }
    }

    /// Several processes may notice it.
    fn event(self, event: String) -> Sheet {
        Sheet {
            event: Some(event),
            ..self
        }
    }

    /// What to do is said already, or there is nothing to do.
    fn calm(self) -> Sheet {
        Sheet {
            not_you: false,
            ..self
        }
    }
}

pub fn write(news: &News) -> Sheet {
    let account = |title, text: String, page| Sheet::new(Kind::Account, title, text, page);
    let key = |title, text: String| Sheet::new(Kind::Keys, title, text, KEYS);
    match news {
        News::NewBrowser {
            at,
            browser,
            address,
            ..
        } => Sheet::new(
            Kind::SignIn,
            "Somebody signed in with a new browser",
            "Your account was opened with a browser that it has not seen before.",
            BROWSERS,
        )
        .brief(format!("{}, from {address}", browser_name(browser)))
        .block(facts(vec![], browser, *at, address)),
        News::NewPlace {
            program,
            at,
            browser,
            address,
        } => Sheet::new(
            Kind::SignIn,
            "Somebody typed your password in a new place",
            format!(
                "Your address and password were typed in {program}, from a network that your account has not seen \
                 before."
            ),
            BROWSERS,
        )
        .brief(format!(
            "In {program}: {}, from {address}",
            browser_name(browser)
        ))
        .block(facts(
            vec![("Program", program.clone())],
            browser,
            *at,
            address,
        )),
        News::PasswordRests => account(
            "Your password was switched off",
            "Somebody entered a wrong password or code for your account 100 times in a row. To stop them, your \
             password does not work any more, not even the right one. Nobody got in."
                .into(),
            WAYS,
        )
        .more(
            "Browsers you have used before are not affected and can still sign in, and so can your passkeys. Signing \
             in with a passkey switches the password on again. Otherwise ask your administrator to switch it on.",
        )
        .calm(),
        News::PasswordChanged => account(
            "Your password was changed",
            "Your account has a new password.".into(),
            WAYS,
        ),
        News::PasswordChangedIn(program) => account(
            "Your password was changed",
            format!("Your account has a new password. Somebody who is signed in to {program} set it there."),
            WAYS,
        ),
        News::PasswordRemoved => account(
            "Your password was removed",
            "Your account has no password any more. You sign in with a passkey.".into(),
            WAYS,
        ),
        News::PasskeyAdded(name) => account(
            "A passkey was added",
            format!("Your account can now be opened with the passkey \"{name}\"."),
            WAYS,
        ),
        News::PasskeyRemoved(name) => account(
            "A passkey was removed",
            format!("The passkey \"{name}\" does not open your account any more."),
            WAYS,
        ),
        News::AppAdded => account(
            "An authenticator app was added",
            "Your account now takes the codes of a new authenticator app.".into(),
            WAYS,
        ),
        News::AppRemoved => account(
            "The authenticator app was removed",
            "Your account does not take the codes of your authenticator app any more.".into(),
            WAYS,
        ),
        News::RecoveryCodesNew => account(
            "You have new recovery codes",
            "Your account has new recovery codes. The old ones do not work any more.".into(),
            WAYS,
        ),
        News::RecoveryCodeUsed(left) => account(
            "A recovery code was used",
            format!("Somebody signed in to your account with a recovery code. Codes left: {left}."),
            WAYS,
        ),
        News::Linked(what) => account(
            "Another account opens yours",
            format!("{what} was linked to your account and can sign in to it."),
            WAYS,
        ),
        News::Unlinked(what) => account(
            "A linked account was removed",
            format!("{what} does not open your account any more."),
            WAYS,
        ),
        News::MovedIn(program) => account(
            "An account now belongs to yours",
            format!(
                "Your account in {program} is opened with this one from now on. The password that you had there is gone."
            ),
            ACCOUNT,
        ),
        News::MovesOut(program) => account(
            "An account leaves yours",
            format!(
                "Your account in {program} gets a password of its own again. This one does not open it any more then, \
                 and signing out here does not end what goes on there."
            ),
            ACCOUNT,
        ),
        News::AdminRight(true) => account(
            "You are an administrator now",
            "Your account may administer this service. For that it needs a passkey or an authenticator app.".into(),
            WAYS,
        ),
        News::AdminRight(false) => account(
            "You are no administrator any more",
            "Your account may not administer this service any more.".into(),
            ACCOUNT,
        ),
        News::AddressAdded(email) => account(
            "An address was added",
            format!("Your account can now also be opened with the address {email}."),
            ADDRESSES,
        ),
        News::AddressRemoved(email) => account(
            "An address was removed",
            format!("The address {email} was removed from your account."),
            ADDRESSES,
        )
        .calm()
        .block(Block::Warn(
            "Was it not you?",
            format!(
                "Go to the sign-in page, choose \"Cannot sign in?\" and enter {email}. If it was yours before the \
                 others, that works for 7 days. Then remove the addresses you do not know."
            ),
        )),
        News::PrimaryAddress(email) => account(
            "Your primary address was changed",
            format!("Programs now know you by the address {email}."),
            ADDRESSES,
        ),
        News::MailAddress(email) => account(
            "Your mails go to another address",
            format!(
                "Mails that do not go to every address of your account go to {email} from now on. What changes how \
                 your account is opened still goes to all of them."
            ),
            WHERE_TO,
        )
        .brief(format!("Mails that do not go to every address go to {email}.")),
        News::ProgramAddress(program, email) => account(
            "A program knows you by another address",
            format!(
                "{program} knows you by {email} from now on, and sends its mails there. What changes how your account is \
                 opened still goes to all of your addresses."
            ),
            WHERE_TO,
        )
        .brief(format!("{program} knows you by {email}.")),
        News::AddressEverywhere(programs, email) => account(
            "Everything goes to another address",
            format!(
                "Mails of idp go to {email} from now on, and {}. What changes how your account is opened still goes to \
                 all of your addresses.",
                known_by(programs)
            ),
            WHERE_TO,
        )
        .brief(format!("Mails of idp go to {email}, and {}.", known_by(programs))),
        News::CameBack => account(
            "Your account has a new password",
            "Somebody opened your account with a link that was sent by mail, and set a new password.".into(),
            ACCOUNT,
        )
        .more(
            "All browsers are signed out, and linked accounts such as Google are not linked any more. Addresses that \
             were added after the one that got the link are removed from the account.",
        ),
        News::ResetPlanned(at) => account(
            "Your ways to sign in will be removed",
            format!(
                "An administrator will take away your password, passkeys, app and recovery codes, because you lost \
                 them, and every address of the account but one. This happens after {}.",
                when(*at)
            ),
            ACCOUNT,
        )
        .more("After that you set a new password with a link that is sent to that address.")
        .calm()
        .block(Block::Warn(
            "Did you not ask for it?",
            "If you can sign in, sign in and stop it under Account.".into(),
        )),
        News::ResetStopped => account(
            "Your ways to sign in stay",
            "The planned removal of your password, passkeys, app and recovery codes was stopped.".into(),
            WAYS,
        ),
        News::Reset => account(
            "Your ways to sign in were removed",
            "Your old password, passkeys, app and recovery codes do not work any more, and only one address belongs \
             to your account now."
                .into(),
            ("/signin", "Open the sign-in page"),
        )
        .more(
            "If nobody gave you a new password: go to the sign-in page, choose \"Cannot sign in?\" and enter that \
             address.",
        )
        .calm(),
        News::Leaving => account(
            "Your account was removed",
            "Nobody can sign in with your account any more. After 30 days it is gone for good. Until then an \
             administrator can bring it back; ask them if this was not meant to happen."
                .into(),
            ("/signin", "Open the sign-in page"),
        )
        .calm(),
        News::KeyMade(name) => key(
            "A key was made for your account",
            format!(
                "The key \"{name}\" works in your place from now on, in the programs and with the limits that were \
                 chosen for it."
            ),
        )
        .brief(format!("\"{name}\" works in your place from now on.")),
        News::KeyWidened(name) => key(
            "A key may do more now",
            format!("The key \"{name}\", which works in your place, may do more than before, or for longer."),
        ),
        News::KeyRenewed(name) => key(
            "A key has a new secret",
            format!(
                "The key \"{name}\", which works in your place, has a new secret. Whoever has the one before can use \
                 it for another day at most."
            ),
        )
        .brief(format!("\"{name}\". The one before works for another day at most.")),
        News::AppConnected(name, host) => key(
            "An app was connected with your account",
            format!(
                "The app from {host} works in your place from now on, in one program and with the limit that was \
                 chosen for it. Under Account it is called \"{name}\"."
            ),
        )
        .brief(format!("\"{name}\", from {host}, works in your place from now on.")),
        // Whoever has the copy of a secret is somebody else, so nobody can
        // switch this off.
        News::AppCutOff(name) => account(
            "The connection of an app was ended",
            format!(
                "\"{name}\", an app that worked in your place, showed a secret that it had used before. Either \
                 something went wrong in the app, or somebody has a copy. To be safe the connection was ended."
            ),
            KEYS,
        )
        .more("If you still use the app, connect it again. If you do not know it, tell your administrator.")
        .calm(),
        // Nothing has changed, so nothing about what to do if it was not you.
        // What it asks for and why are its own words, and not for a mail.
        News::KeyWishes(name) => Sheet::new(
            Kind::Asks,
            "An agent asks you for something",
            format!("\"{name}\", which works in your place, would like to do something that it may not do."),
            ("/account#keys", "Look at what it asks for"),
        )
        .more(
            "You can say yes or no under Account, Keys and agents. As long as you say nothing, nothing changes.",
        ),
        News::Answer {
            number,
            text,
            cursor,
        } => Sheet::new(
            Kind::Answers,
            "An answer to what you reported",
            format!("There is an answer to your report #{number}:"),
            ACCOUNT,
        )
        .event(format!("answer {cursor}"))
        .brief(format!("Report #{number}: {}", short(text)))
        .block(Block::Quote(text.clone()))
        .block(Block::Quiet(
            "Nobody reads replies to this mail. If something is still wrong, report it once more and name the number."
                .into(),
        )),
        News::OnMachine(what) => on_machine(*what),
        News::TypingPauses(program) => Sheet::new(
            Kind::Machine,
            "Many wrong passwords came through a program",
            format!(
                "Within an hour, 100 wrong passwords were typed in {program}. For now nobody can type one there; \
                 people sign in here instead, and nobody got in."
            ),
            PROGRAMS,
        )
        .event(format!("typing {program} {}", now().date()))
        .more(
            "Somebody may be guessing, or the program itself is not in good hands. If you do not know why, take away \
             under Administration, Programs that passwords may be typed there.",
        ),
        News::Writes {
            writer,
            by_person,
            term,
        } => {
            let (kind, why) = match by_person {
                true => (
                    Kind::Writes,
                    ". Somebody who has access to the machine wanted it so",
                ),
                false => (
                    Kind::Machine,
                    ", because the other one was gone. Nobody had to do anything, and nothing that was confirmed is lost",
                ),
            };
            let text = format!("Instance {writer} of idp answers people now{why}.");
            Sheet::new(kind, "Another instance of idp writes now", text, HEALTH)
                .event(format!("writes {term}"))
                .more(
                    "The other one has to be made its copy again: follow.sh there (docu/deployment.md, \"A second \
                     instance\"). Until then there is one machine only.",
                )
        }
        News::Alone { writer, since } => Sheet::new(
            Kind::Stands,
            "idp has no copy at the moment",
            format!(
                "Instance {writer} of idp goes on alone: the other one does not answer. People notice nothing, but if \
                 this machine breaks now, what is changed from now on is lost."
            ),
            HEALTH,
        )
        .event(format!("alone {writer} {}", since.unix_timestamp()))
        .more("When the other one is back, it follows by itself."),
        News::Late(what, since) => late(*what, *since),
    }
}

fn on_machine(what: OnMachine) -> Sheet {
    let (title, done) = match what {
        OnMachine::Link => (
            "Emergency: a link to sign in was made",
            "made a link that signs an administrator in without password or passkey. It works once, for 15 minutes",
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
            "restored idp from a backup. Everybody has to sign in again, and what was changed since the backup may be \
             missing: look at your passkeys and addresses",
        ),
        OnMachine::SealingKey => (
            "The sealing key was changed",
            "changed the key that protects passwords and secrets in the database",
        ),
    };
    let text = format!("Somebody who has access to the machine idp runs on {done}.");
    Sheet::new(Kind::Machine, title, text, LOG).block(Block::Warn(
        "Was it nobody you know of?",
        "Then somebody else has access to the machine: act at once.".into(),
    ))
}

fn late(what: Late, since: Option<Time>) -> Sheet {
    let stands = |title, text: &str| Sheet::new(Kind::Stands, title, text, HEALTH);
    let not_written = |title, what| {
        let since = since.map_or(String::new(), |at| format!(" since {}", when(at)));
        let text = format!(
            "idp could not write {what}{since}. If the machine breaks now, what was changed since is lost."
        );
        stands(title, &text)
            .more("Look into the log of the service: is the disk full, or the folder gone?")
    };
    let (word, sheet) = match what {
        Late::Backup => ("backup", not_written("The backup is late", "a backup")),
        Late::Journal => (
            "journal",
            not_written("The journal is late", "the journal, the copy of the log"),
        ),
        Late::Disk => (
            "disk",
            stands(
                "The disk of idp is nearly full",
                "The disk on which idp and its backups lie is more than 85 % full. Once it is full, nobody can sign in \
                 any more. Make room now, while everything still runs.",
            ),
        ),
        Late::Copy => (
            "copy",
            stands(
                "The second instance of idp is still missing",
                "There is still one machine only. What was changed since the other one is gone would be lost with it.",
            )
            .more("`idp instance status` on both machines says more."),
        ),
        Late::Witness => (
            "witness",
            stands(
                "The witness of idp does not answer",
                "Two instances and a witness decide who writes. Without the witness no instance takes over by itself, \
                 and the one that writes closes if it loses the other one as well.",
            ),
        ),
        Late::Stranger => (
            "stranger",
            Sheet::new(
                Kind::Machine,
                "Somebody wanted to be the other instance of idp",
                "Somebody in your network came to the port between the two instances with a key that is not known, and \
                 was refused.",
                HEALTH,
            )
            .more(
                "If you have just made a new key for one of them: its certificate is missing at the other one. \
                 Otherwise find out who it was; the log of the service says when.",
            ),
        ),
    };
    // Told again after a day, and not by every process or after every restart.
    let since = since.unwrap_or(Time::UNIX_EPOCH);
    let days = (now() - since).whole_days();
    sheet.event(format!("late {word} {} {days}", since.unix_timestamp()))
}

fn facts(mut first: Vec<(&'static str, String)>, browser: &str, at: Time, address: &str) -> Block {
    first.push(("Browser", browser_name(browser)));
    first.push(("When", when(at)));
    first.push(("Address", address.to_owned()));
    Block::Facts(first)
}

/// Who knows somebody by an address, e.g. "Digest and Field Notes know you by it".
fn known_by(programs: &[String]) -> String {
    match programs {
        [one] => format!("{one} knows you by it"),
        [first @ .., last] => format!("{} and {last} know you by it", first.join(", ")),
        [] => "no program knows you by it".to_owned(),
    }
}

/// The beginning of what somebody wrote, on one line.
fn short(text: &str) -> String {
    const MOST: usize = 140;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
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

/// A day, e.g. "28 December 2026".
pub fn day(t: Time) -> String {
    format!("{} {} {}", t.day(), t.month(), t.year())
}

/// To the minute, e.g. "28 December 2026, 18:30 UTC".
pub fn when(t: Time) -> String {
    format!("{}, {:02}:{:02} UTC", day(t), t.hour(), t.minute())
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

    /// Whatever goes to every address guards the account, so nobody can switch
    /// it off.
    #[test]
    fn what_every_address_hears_always_comes() {
        let name = || "Name".to_owned();
        for news in [
            News::PasswordRests,
            News::PasswordChanged,
            News::PasswordChangedIn(name()),
            News::MovedIn(name()),
            News::MovesOut(name()),
            News::PasswordRemoved,
            News::PasskeyAdded(name()),
            News::PasskeyRemoved(name()),
            News::AppAdded,
            News::AppRemoved,
            News::RecoveryCodesNew,
            News::RecoveryCodeUsed(3),
            News::Linked(name()),
            News::Unlinked(name()),
            News::AdminRight(true),
            News::AdminRight(false),
            News::AddressAdded(name()),
            News::AddressRemoved(name()),
            News::PrimaryAddress(name()),
            News::MailAddress(name()),
            News::ProgramAddress(name(), name()),
            News::AddressEverywhere(vec![name()], name()),
            News::CameBack,
            News::ResetPlanned(Time::UNIX_EPOCH),
            News::ResetStopped,
            News::Reset,
            News::Leaving,
        ] {
            assert!(news.is_for_every_address(), "{news:?}");
            assert_eq!(write(&news).kind(), Kind::Account, "{news:?}");
        }
    }

    /// Whatever may wait has no name: only one process knows of it. And what to do
    /// is said in a mail about several things as well.
    #[test]
    fn what_waits_is_said_in_full() {
        let name = || "Name".to_owned();
        for news in [
            News::PasswordChanged,
            News::MovedIn(name()),
            News::MailAddress(name()),
            News::ProgramAddress(name(), name()),
            News::KeyMade(name()),
            News::AppConnected(name(), name()),
        ] {
            let sheet = write(&news);
            assert!(news.may_wait() && sheet.name().is_none(), "{news:?}");
            assert!(!sheet.thing().text.is_empty(), "{news:?}");
        }
        let gone = write(&News::AddressRemoved("ada@example.test".into())).thing();
        assert!(
            gone.text
                .contains("\nWas it not you? Go to the sign-in page")
        );
        for news in [
            News::PasswordRests,
            News::CameBack,
            News::ResetPlanned(Time::UNIX_EPOCH),
            News::Reset,
            News::Leaving,
            News::AppCutOff(name()),
        ] {
            assert!(!news.may_wait(), "{news:?}");
        }
    }

    #[test]
    fn programs_stand_in_one_sentence() {
        let names = |n: usize| {
            ["Digest", "Field Notes", "Library"][..n]
                .iter()
                .map(|&n| n.to_owned())
        };
        for (n, said) in [
            (1, "Digest knows you by it"),
            (2, "Digest and Field Notes know you by it"),
            (3, "Digest, Field Notes and Library know you by it"),
        ] {
            assert_eq!(known_by(&names(n).collect::<Vec<_>>()), said);
        }
    }

    #[test]
    fn a_late_backup_has_one_name_a_day() {
        let name = |since| write(&News::Late(Late::Backup, since)).event;
        let since = now() - idp_core::kernel::Duration::hours(30);
        assert_eq!(name(Some(since)), name(Some(since)));
        assert_ne!(name(Some(since)), name(None));
        assert!(name(Some(since)).unwrap().ends_with(" 1"), "the second day");
    }

    #[test]
    fn a_long_answer_is_short_in_the_list() {
        assert_eq!(short(" One\n two "), "One two");
        let long = short(&"ä".repeat(200));
        assert_eq!((long.chars().count(), long.ends_with('…')), (141, true));
    }
}
