//! Who may make which call. A new one is closed until it is written here, and
//! a test fails for one that is not (contracts/http.md).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Anybody, before signing in.
    Public,
    /// A signed-in person, for their own account.
    SignedIn,
    /// An administrator who has proved lately that it is them.
    Admin,
    /// An administrator who confirms this very call (FR-022).
    Act,
    /// An administrator who has proved lately that it is them, and who confirms
    /// the call if somebody gets more by it that manages (T40).
    Weighed,
}

/// What an open page asks by itself, again and again. It is no use of the
/// session, which would otherwise go on as long as a window is open.
pub const BY_ITSELF: &[&str] = &["/idp.v1.NotificationService/LookAtBell"];

const PUBLIC: &[&str] = &[
    "/idp.v1.SignInService/BeginAttempt",
    "/idp.v1.SignInService/TryPassword",
    "/idp.v1.SignInService/TryCode",
    "/idp.v1.SignInService/AskPasskey",
    "/idp.v1.SignInService/TryPasskey",
    "/idp.v1.SignInService/AskUpstream",
    "/idp.v1.SignInService/TryUpstream",
    "/idp.v1.SignInService/TryEmergencyLink",
    "/idp.v1.SignInService/SignOut",
    "/idp.v1.JoinService/LookAtInvitation",
    "/idp.v1.JoinService/AskJoinCode",
    "/idp.v1.JoinService/CheckJoinCode",
    "/idp.v1.JoinService/Join",
    "/idp.v1.RecoveryService/AskLink",
    "/idp.v1.RecoveryService/LookAtLink",
    "/idp.v1.RecoveryService/SetPasswordByLink",
    "/idp.v1.VisitService/LookAtRequest",
    "/idp.v1.MoveService/LookAtMove",
    "/idp.v1.MoveService/AskMoveCode",
    "/idp.v1.MoveService/MoveIn",
];

const SIGNED_IN: &[&str] = &[
    "/idp.v1.MeService/GetMe",
    "/idp.v1.MeService/ListSessions",
    "/idp.v1.MeService/EndSession",
    "/idp.v1.MeService/EndOtherSessions",
    "/idp.v1.MeService/SetName",
    "/idp.v1.MeService/GetPhoto",
    "/idp.v1.MeService/SetPhoto",
    "/idp.v1.MeService/SetLanguage",
    "/idp.v1.MeService/StopMyReset",
    "/idp.v1.MeService/Leave",
    "/idp.v1.VisitService/ListVisits",
    "/idp.v1.VisitService/EndVisit",
    "/idp.v1.MoveService/Agree",
    "/idp.v1.AddressService/ListAddresses",
    "/idp.v1.AddressService/AskAddress",
    "/idp.v1.AddressService/ConfirmAddress",
    "/idp.v1.AddressService/SetPrimaryAddress",
    "/idp.v1.AddressService/SetMailAddress",
    "/idp.v1.AddressService/SetProgramAddress",
    "/idp.v1.AddressService/UseAddressEverywhere",
    "/idp.v1.AddressService/RemoveAddress",
    "/idp.v1.LogService/ListOwnEntries",
    "/idp.v1.FactorService/GetFactors",
    "/idp.v1.FactorService/SetPassword",
    "/idp.v1.FactorService/RemovePassword",
    "/idp.v1.FactorService/SetOnlyHere",
    "/idp.v1.FactorService/AskNewPasskey",
    "/idp.v1.FactorService/AddPasskey",
    "/idp.v1.FactorService/RenamePasskey",
    "/idp.v1.FactorService/RemovePasskey",
    "/idp.v1.FactorService/NewApp",
    "/idp.v1.FactorService/AddApp",
    "/idp.v1.FactorService/RemoveApp",
    "/idp.v1.FactorService/NewRecoveryCodes",
    "/idp.v1.FactorService/AskNewLink",
    "/idp.v1.FactorService/AddLink",
    "/idp.v1.FactorService/RemoveLink",
    "/idp.v1.FactorService/AskAct",
    "/idp.v1.FactorService/ConfirmAct",
    "/idp.v1.AgentService/ListKeys",
    "/idp.v1.AgentService/MakeKey",
    "/idp.v1.AgentService/ChangeKey",
    "/idp.v1.AgentService/NewKeySecret",
    "/idp.v1.AgentService/EndKey",
    "/idp.v1.AgentService/GrantWish",
    "/idp.v1.AgentService/RefuseWish",
    "/idp.v1.AgentService/LookAtApp",
    "/idp.v1.AgentService/ConnectApp",
    "/idp.v1.AgentService/RefuseApp",
    "/idp.v1.ReportService/SubmitReport",
    "/idp.v1.NotificationService/LookAtBell",
    "/idp.v1.NotificationService/ListNotifications",
    "/idp.v1.NotificationService/MarkRead",
    "/idp.v1.NotificationService/GetWays",
    "/idp.v1.NotificationService/ChoosePreset",
    "/idp.v1.NotificationService/ChooseWay",
    "/idp.v1.NotificationService/ListOwnPrograms",
    "/idp.v1.NotificationService/GetProgramWays",
    "/idp.v1.NotificationService/ChooseProgramPreset",
    "/idp.v1.NotificationService/ChooseProgramWay",
    "/idp.v1.NotificationService/ChooseProgramPush",
];

const ADMIN: &[&str] = &[
    "/idp.v1.PeopleService/ListPeople",
    "/idp.v1.PeopleService/GetPerson",
    "/idp.v1.PeopleService/SuspendPerson",
    "/idp.v1.PeopleService/ResumePerson",
    "/idp.v1.PeopleService/UnlockPassword",
    "/idp.v1.PeopleService/SetUsername",
    "/idp.v1.PeopleService/StopReset",
    "/idp.v1.PeopleService/RemovePerson",
    "/idp.v1.PeopleService/BringBackPerson",
    "/idp.v1.PeopleService/ListInvitations",
    "/idp.v1.PeopleService/WithdrawInvitation",
    "/idp.v1.PeopleService/ListGroups",
    "/idp.v1.PeopleService/AddGroup",
    "/idp.v1.PeopleService/RenameGroup",
    "/idp.v1.ProgramService/ListPrograms",
    "/idp.v1.ProgramService/GetProgram",
    "/idp.v1.ProgramService/RemoveProgram",
    "/idp.v1.PairingService/GetPairing",
    "/idp.v1.PairingService/ListPairings",
    "/idp.v1.PairingService/Withdraw",
    "/idp.v1.PairingService/LookAtCode",
    "/idp.v1.PairingService/Refuse",
    "/idp.v1.OutpostService/ListOutposts",
    "/idp.v1.OutpostService/RemoveOutpost",
    "/idp.v1.OutpostService/RemoveHost",
    "/idp.v1.SettingsService/GetSettings",
    "/idp.v1.SettingsService/ChangeSettings",
    "/idp.v1.UpstreamService/ListUpstreams",
    "/idp.v1.UpstreamService/RemoveUpstream",
    "/idp.v1.MailService/GetMailSettings",
    "/idp.v1.MailService/SendTestMail",
    "/idp.v1.LogService/ListEntries",
    "/idp.v1.HealthService/GetHealth",
    "/idp.v1.DeletionService/ListOpenDeletions",
    "/idp.v1.DeletionService/CloseDeletion",
    "/idp.v1.RightsService/ListRights",
    "/idp.v1.RightsService/GetHolderRights",
    "/idp.v1.RightsService/Weigh",
    "/idp.v1.RightsService/WhyNot",
    "/idp.v1.RightsService/ListRules",
    "/idp.v1.AgentService/ListKeysOf",
    "/idp.v1.AgentService/EndKeyOf",
];

/// Who gets a right, where answers go, how a program proves itself.
const ACT: &[&str] = &[
    "/idp.v1.PeopleService/SetAdmin",
    "/idp.v1.PeopleService/PlanReset",
    "/idp.v1.ProgramService/AddProgram",
    "/idp.v1.ProgramService/ChangeProgram",
    "/idp.v1.ProgramService/NewSecret",
    "/idp.v1.PairingService/NewKey",
    "/idp.v1.PairingService/Approve",
    "/idp.v1.OutpostService/AddOutpost",
    "/idp.v1.OutpostService/NewLine",
    "/idp.v1.OutpostService/AddHost",
    "/idp.v1.OutpostService/ChangeHost",
    "/idp.v1.UpstreamService/SetUpstream",
];

/// Whatever decides what people may do inside programs.
const WEIGHED: &[&str] = &[
    "/idp.v1.PeopleService/SetGroups",
    "/idp.v1.PeopleService/RemoveGroup",
    "/idp.v1.PeopleService/Invite",
    "/idp.v1.ProgramService/SetAccess",
    "/idp.v1.RightsService/GiveRole",
    "/idp.v1.RightsService/TakeRole",
    "/idp.v1.RightsService/SetOwnRole",
    "/idp.v1.RightsService/RemoveOwnRole",
    "/idp.v1.RightsService/DecideManifest",
    "/idp.v1.RightsService/SetRule",
    "/idp.v1.RightsService/RemoveRule",
    "/idp.v1.RightsService/SetNetwork",
    "/idp.v1.RightsService/RemoveNetwork",
    "/idp.v1.RightsService/SetKnowsWhere",
];

/// Programs make these, with a token of their own: no session opens them, and
/// they are served beside the others (`channel.rs`).
#[cfg(test)]
const PROGRAMS: &[&str] = crate::channel::INTERNAL;

/// None: nobody.
pub fn of(procedure: &str) -> Option<Access> {
    if PUBLIC.contains(&procedure) {
        Some(Access::Public)
    } else if SIGNED_IN.contains(&procedure) {
        Some(Access::SignedIn)
    } else if ADMIN.contains(&procedure) {
        Some(Access::Admin)
    } else if ACT.contains(&procedure) {
        Some(Access::Act)
    } else if WEIGHED.contains(&procedure) {
        Some(Access::Weighed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    #[test]
    fn the_list_and_the_contract_agree() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../proto/idp/v1");
        let mut contract = BTreeSet::new();
        for file in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let mut service = String::new();
            for line in text.lines().map(str::trim) {
                let mut words = line.split([' ', '(']);
                match (words.next(), words.next()) {
                    (Some("service"), Some(name)) => service = name.to_owned(),
                    (Some("rpc"), Some(name)) => {
                        contract.insert(format!("/idp.v1.{service}/{name}"));
                    }
                    _ => {}
                }
            }
        }
        let listed: Vec<&str> = [PUBLIC, SIGNED_IN, ADMIN, ACT, WEIGHED, PROGRAMS].concat();
        let once: BTreeSet<String> = listed.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(once.len(), listed.len(), "one place each");
        assert_eq!(contract, once);
        for path in BY_ITSELF {
            assert!(SIGNED_IN.contains(path), "{path}: it only looks");
        }
        for path in PROGRAMS {
            assert_eq!(of(path), None, "{path}: not for people");
        }
        assert_eq!(of("/idp.v1.MeService/Nothing"), None);
    }

    /// T40: who writes to a table that rights depend on, and why nobody gets
    /// more by it unseen. A new one has to say so here.
    #[test]
    fn whoever_changes_rights_is_weighed() {
        let weighed = |calls: &[&str]| {
            let all = calls.iter().map(|c| format!("/idp.v1.{c}"));
            all.for_each(|c| assert_eq!(of(&c), Some(Access::Weighed), "{c}"));
        };
        weighed(&[
            "PeopleService/SetGroups",
            "PeopleService/RemoveGroup",
            "PeopleService/Invite",
            "ProgramService/SetAccess",
            "RightsService/GiveRole",
            "RightsService/TakeRole",
            "RightsService/SetOwnRole",
            "RightsService/RemoveOwnRole",
            "RightsService/DecideManifest",
            "RightsService/SetRule",
            "RightsService/RemoveRule",
            "RightsService/SetNetwork",
            "RightsService/RemoveNetwork",
            "RightsService/SetKnowsWhere",
        ]);
        let known = [
            // The groups of an account: SetGroups. Joining brings those of the
            // invitation, which counted as a member since it was sent. Whoever
            // is let in again (ResumePerson, BringBackPerson) counted all the
            // time as if they were there.
            "account/pg.rs write_names",
            "account/pg.rs update",
            "account/pg.rs insert",
            "account/pg.rs add_invitation",
            // Whoever is deleted for good only loses.
            "account/pg.rs remove",
            // AddGroup and RenameGroup: its name gives nothing.
            "account/pg.rs save_group",
            "account/pg.rs remove_group",
            // SetAccess. AddProgram begins with nobody and no manifest, and so
            // does a program that connects itself; ChangeProgram, NewSecret and
            // connecting anew change neither.
            "provider/pg.rs write_lists",
            "provider/pg.rs insert",
            "provider/pg.rs save",
            "provider/pg.rs remove_client",
            // Notes that somebody has signed in there.
            "provider/pg.rs redeem",
            // Another key for the hosts of an outpost, and their end.
            "outpost/pg.rs join",
            "outpost/pg.rs remove",
            // The calls of RightsService. A manifest that a program sends is
            // weighed by the core, and waits if somebody gets more by it.
            "permission/pg.rs save",
            "permission/pg.rs save_own_role",
            "permission/pg.rs save_grant",
            "permission/pg.rs save_program_grant",
            // Notes when a program last used its role.
            "permission/pg.rs used",
            "permission/pg.rs save_program",
            "permission/pg.rs save_rule",
            "permission/pg.rs save_network",
        ];
        let tables = [
            "accounts",
            "groups",
            "group_members",
            "invitation_groups",
            "clients",
            "client_access",
            "client_groups",
            "catalogues",
            "own_roles",
            "grants",
            "program_grants",
            "rules",
            "networks",
        ];
        // These change nothing but the count of wrong passwords.
        let counts = "UPDATE accounts SET failures_in_a_row";
        let mut found = BTreeSet::new();
        for module in [
            "account",
            "audit",
            "keys",
            "mail",
            "outpost",
            "permission",
            "provider",
            "tenant",
            "upstream",
        ] {
            let file = format!("{module}/pg.rs");
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .join(&file);
            let text = std::fs::read_to_string(path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            let mut name = "";
            for line in code.lines() {
                if let Some((_, rest)) = line.split_once("fn ") {
                    name = rest.split(['(', '<']).next().unwrap();
                }
                let writes = |table: &&str| {
                    ["INSERT INTO", "UPDATE", "DELETE FROM"].iter().any(|verb| {
                        let begin = format!("{verb} {table}");
                        let rest = line.split_once(&begin).map(|(_, rest)| rest);
                        rest.is_some_and(|r| {
                            !r.starts_with(|c: char| c == '_' || c.is_alphabetic())
                        })
                    })
                };
                if !line.contains(counts) && tables.iter().any(writes) {
                    found.insert(format!("{file} {name}"));
                }
            }
        }
        let known: BTreeSet<String> = known.iter().map(|k| (*k).to_owned()).collect();
        assert_eq!(found, known);
    }
}
