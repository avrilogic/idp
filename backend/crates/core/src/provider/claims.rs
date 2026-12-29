use super::{Client, Logout, Person, ServiceSession};

/// What a program can ask for.
pub const SCOPES: &[&str] = &["openid", "email", "profile", "groups"];

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(i64),
    Flag(bool),
    List(Vec<String>),
    /// Something that is there and says nothing more.
    Bare(&'static str),
}

/// What idp says about somebody, in this order.
#[derive(Clone, Debug, PartialEq)]
pub struct Claims(pub Vec<(&'static str, Value)>);

/// About the person: only what the scopes name, and only groups that have to
/// do with this program.
pub(super) fn person(p: &Person, client: &Client, scopes: &[String]) -> Claims {
    let asked = |scope: &str| scopes.iter().any(|s| s == scope);
    let mut all = vec![("sub", Value::Text(p.id.to_string()))];
    if asked("email") {
        all.push(("email", Value::Text(p.email.clone())));
        // idp hands out no other (docu/accounts.md).
        all.push(("email_verified", Value::Flag(true)));
    }
    if asked("profile") {
        all.push(("name", Value::Text(p.name.clone())));
        if let Some(username) = &p.username {
            all.push(("preferred_username", Value::Text(username.clone())));
        }
        if let Some(language) = &p.language {
            all.push(("locale", Value::Text(language.clone())));
        }
    }
    if asked("groups") {
        let groups = client.groups_of(p).map(str::to_owned).collect();
        all.push(("groups", Value::List(groups)));
    }
    Claims(all)
}

/// About the sign-in.
pub(super) fn sign_in(s: &ServiceSession) -> Claims {
    Claims(vec![
        ("sid", Value::Text(s.id.to_string())),
        ("auth_time", Value::Number(s.signed_in_at.unix_timestamp())),
        ("acr", Value::Text(s.acr.clone())),
        ("amr", Value::List(s.amr.clone())),
    ])
}

/// That somebody is signed out (Back-Channel Logout 1.0, section 2.4).
pub(super) fn sign_out(l: &Logout) -> Claims {
    Claims(vec![
        ("sub", Value::Text(l.account.to_string())),
        ("sid", Value::Text(l.sid.to_string())),
        (
            "events",
            Value::Bare("http://schemas.openid.net/event/backchannel-logout"),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::client::tests::{client, new, person as somebody};
    use super::*;

    #[test]
    fn a_scope_shows_what_it_names() {
        let ada = somebody(1, &[(7, "family")]);
        let wiki = client(new()).unwrap();
        for (scopes, expected) in [
            (&["openid"][..], &["sub"][..]),
            (&["openid", "email"], &["sub", "email", "email_verified"]),
            (
                &["openid", "profile"],
                &["sub", "name", "preferred_username"],
            ),
            (&["openid", "groups"], &["sub", "groups"]),
        ] {
            let scopes: Vec<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
            let all = person(&ada, &wiki, &scopes).0;
            let names: Vec<&str> = all.iter().map(|(n, _)| *n).collect();
            assert_eq!(names, expected);
            // Its groups have nothing to do with this program.
            let groups = all.iter().find(|(n, _)| *n == "groups");
            assert!(groups.is_none_or(|(_, v)| *v == Value::List(vec![])));
        }
    }
}
