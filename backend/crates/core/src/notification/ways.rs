//! What can be told, on which ways, and what each person chose.

use std::collections::BTreeMap;

use crate::kernel::{Kind as Refusal, Result, Uuid, refusal};

/// What news is about. A new kind needs a line in each function here, and one
/// in the page (webui/src/lib/notifications/kinds.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The account opens in another way from now on, or not any more.
    Account,
    /// Somebody signed in where they never did before.
    SignIn,
    /// To administrators: somebody was at the machine itself, or it is under
    /// attack.
    Machine,
    /// Keys and apps that work in somebody's place.
    Keys,
    /// An agent asks its owner.
    Asks,
    /// Answers to reports.
    Answers,
    /// To administrators: something stands still.
    Stands,
    /// To administrators: somebody handed the work to another instance.
    Writes,
}

/// When a mail comes. Another way, e.g. to a phone, is a field of its own in
/// [`Way`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mail {
    AtOnce,
    /// With everything else of the day.
    Daily,
    Never,
}

/// How one kind reaches somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    /// Whether it is in the list in idp.
    pub listed: bool,
    pub mail: Mail,
    /// The address for its mails; None: the one for all mails. One that is gone
    /// counts as none.
    pub address: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// By mail at once only what cannot wait.
    #[default]
    Quiet,
    /// Everything by mail, at once.
    All,
    /// What was chosen for each kind.
    Own,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Account,
        Kind::SignIn,
        Kind::Machine,
        Kind::Keys,
        Kind::Asks,
        Kind::Answers,
        Kind::Stands,
        Kind::Writes,
    ];

    /// Its name in the database and in the log.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Account => "account",
            Kind::SignIn => "sign_in",
            Kind::Machine => "machine",
            Kind::Keys => "keys",
            Kind::Asks => "asks",
            Kind::Answers => "answers",
            Kind::Stands => "stands",
            Kind::Writes => "writes",
        }
    }

    pub fn read(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.word() == word)
    }

    pub fn for_admins(self) -> bool {
        matches!(self, Kind::Machine | Kind::Stands | Kind::Writes)
    }

    /// Whether it stays on top of the list until it has an answer.
    pub fn waits(self) -> bool {
        self == Kind::Asks
    }

    /// When its mail may come. Whoever got into an account would first switch
    /// off what tells its owner, so what guards the account has no choice (T15).
    pub fn mails(self) -> &'static [Mail] {
        match self {
            Kind::Account | Kind::SignIn | Kind::Machine => &[Mail::AtOnce],
            Kind::Keys | Kind::Stands => &[Mail::AtOnce, Mail::Daily],
            Kind::Asks | Kind::Answers | Kind::Writes => {
                &[Mail::AtOnce, Mail::Daily, Mail::Never]
            }
        }
    }

    /// Whether there is anything to choose.
    pub fn is_free(self) -> bool {
        self.mails().len() > 1
    }

    pub fn may_be_silent(self) -> bool {
        self.mails().contains(&Mail::Never)
    }

    fn quiet(self) -> Mail {
        match self {
            Kind::Keys => Mail::Daily,
            Kind::Writes => Mail::Never,
            _ => Mail::AtOnce,
        }
    }
}

impl Mail {
    pub fn word(self) -> &'static str {
        match self {
            Mail::AtOnce => "at_once",
            Mail::Daily => "daily",
            Mail::Never => "never",
        }
    }

    pub fn read(word: &str) -> Option<Mail> {
        let mut all = [Mail::AtOnce, Mail::Daily, Mail::Never].into_iter();
        all.find(|m| m.word() == word)
    }
}

impl Preset {
    pub fn word(self) -> &'static str {
        match self {
            Preset::Quiet => "quiet",
            Preset::All => "all",
            Preset::Own => "own",
        }
    }

    pub fn read(word: &str) -> Option<Preset> {
        let mut all = [Preset::Quiet, Preset::All, Preset::Own].into_iter();
        all.find(|p| p.word() == word)
    }
}

impl Way {
    /// For the log.
    pub fn words(&self) -> String {
        let listed = if self.listed { "listed" } else { "not listed" };
        let address = self.address.map(|id| format!(", address:{id}"));
        let mail = self.mail.word();
        format!("{listed}, mail {mail}{}", address.unwrap_or_default())
    }
}

/// What one person chose. It changes through its methods only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ways {
    preset: Preset,
    /// Counts with `Preset::Own`; the address in it always does.
    own: BTreeMap<Kind, Way>,
}

impl Ways {
    /// For stores. What a kind does not allow (any more) is left out.
    pub fn restore(preset: Preset, own: impl IntoIterator<Item = (Kind, Way)>) -> Ways {
        let own = own.into_iter();
        let own = own.filter(|(k, w)| k.is_free() && k.mails().contains(&w.mail));
        Ways {
            preset,
            own: own.collect(),
        }
    }

    pub fn preset(&self) -> Preset {
        self.preset
    }

    pub fn own(&self) -> &BTreeMap<Kind, Way> {
        &self.own
    }

    /// How a kind goes now.
    pub fn way(&self, kind: Kind) -> Way {
        let own = self.own.get(&kind);
        let preset = |mail| Way {
            listed: true,
            mail,
            address: own.and_then(|w| w.address),
        };
        match self.preset {
            Preset::Own => own.copied().unwrap_or(preset(kind.quiet())),
            Preset::Quiet => preset(kind.quiet()),
            Preset::All => preset(Mail::AtOnce),
        }
    }

    pub fn choose_preset(&mut self, preset: Preset) {
        if preset == Preset::Own {
            self.write_down();
        }
        self.preset = preset;
    }

    /// Another address alone leaves the preset as it is.
    pub fn choose(&mut self, kind: Kind, way: Way) -> Result<()> {
        if !kind.is_free() || !kind.mails().contains(&way.mail) {
            let text = "this mail cannot be switched off: it guards the account";
            return Err(refusal(Refusal::Precondition, text));
        }
        let now = self.way(kind);
        if (now.listed, now.mail) != (way.listed, way.mail) {
            self.write_down();
            self.preset = Preset::Own;
        }
        self.own.insert(kind, way);
        Ok(())
    }

    /// Goes on from what is shown.
    fn write_down(&mut self) {
        if self.preset != Preset::Own {
            let all = Kind::ALL.into_iter().filter(|k| k.is_free());
            self.own = all.map(|k| (k, self.way(k))).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(listed: bool, mail: Mail) -> Way {
        Way {
            listed,
            mail,
            address: None,
        }
    }

    #[test]
    fn what_guards_the_account_has_no_choice() {
        for kind in Kind::ALL {
            assert_eq!(Kind::read(kind.word()), Some(kind));
            assert!(kind.mails().contains(&kind.quiet()), "{kind:?}");
            for preset in [Preset::Quiet, Preset::All, Preset::Own] {
                let mut ways = Ways::default();
                ways.choose_preset(preset);
                for mail in [Mail::AtOnce, Mail::Daily, Mail::Never] {
                    let before = ways.clone();
                    let done = ways.choose(kind, way(false, mail));
                    let allowed = kind.is_free() && kind.mails().contains(&mail);
                    assert_eq!(done.is_ok(), allowed, "{kind:?} {mail:?}");
                    if allowed {
                        assert_eq!(ways.way(kind), way(false, mail));
                    } else {
                        assert_eq!(ways, before);
                    }
                }
            }
        }
        for kind in [Kind::Account, Kind::SignIn, Kind::Machine] {
            let off = [(kind, way(false, Mail::Never))];
            let ways = Ways::restore(Preset::Own, off);
            assert_eq!(ways.way(kind), way(true, Mail::AtOnce), "not even there");
        }
    }

    #[test]
    fn one_change_goes_on_from_the_preset() {
        let mut ways = Ways::default();
        assert_eq!(ways.way(Kind::Keys), way(true, Mail::Daily));
        ways.choose_preset(Preset::All);
        assert_eq!(ways.way(Kind::Keys), way(true, Mail::AtOnce));

        ways.choose(Kind::Asks, way(true, Mail::Never)).unwrap();
        assert_eq!(ways.preset(), Preset::Own);
        assert_eq!(ways.way(Kind::Asks), way(true, Mail::Never));
        assert_eq!(ways.way(Kind::Keys), way(true, Mail::AtOnce), "as before");

        // An address is a choice of its own.
        let mut ways = Ways::default();
        let address = Some(Uuid::from_u128(7));
        let keys = Way {
            address,
            ..way(true, Mail::Daily)
        };
        ways.choose(Kind::Keys, keys).unwrap();
        assert_eq!((ways.preset(), ways.way(Kind::Keys)), (Preset::Quiet, keys));
        ways.choose_preset(Preset::All);
        assert_eq!(ways.way(Kind::Keys).address, address);
        ways.choose_preset(Preset::Own);
        assert_eq!(ways.way(Kind::Keys).address, address);
    }
}
