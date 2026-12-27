//! The dependency rule of the constitution as a test. The crate boundary does
//! most of the work: `idp-core` cannot use what its Cargo.toml does not
//! name. This test guards that list and the borders between modules. A
//! failing test means the code is in the wrong place. Widening the rule is a
//! change of the constitution, not a fix.

use std::fs;
use std::path::{Path, PathBuf};

/// What the core may depend on: nothing that does input or output. `idp-rights`
/// is our own, without dependencies (constitution 1.2.0, II).
const CORE_CRATES: &[&str] = &["async-trait", "idp-rights", "time", "url", "uuid"];

/// What the core gets from its service or from a port instead.
const NOT_IN_CORE: &[(&str, &str)] = &[
    ("now_utc", "use the service's `now`"),
    ("SystemTime", "use the service's `now`"),
    ("Instant", "use the service's `now`"),
    ("Uuid::now_v7", "use the service's `new_id`"),
    ("Uuid::new_v", "use the service's `new_id`"),
    ("std::fs", "put it behind a port"),
    ("std::net", "put it behind a port"),
    ("std::env", "put it behind a port"),
    ("std::process", "put it behind a port"),
];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Every Rust file below `dir` with its path relative to it, without
/// comments and without the tests at its end.
fn sources(dir: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(next) = open.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = fs::read_to_string(&path).unwrap();
                let code: Vec<&str> = text
                    .lines()
                    .take_while(|l| l.trim() != "#[cfg(test)]")
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .collect();
                let name = path.strip_prefix(dir).unwrap().to_string_lossy();
                found.push((name.replace('\\', "/"), code.join("\n")));
            }
        }
    }
    assert!(found.len() > 5, "the test looks in the wrong place");
    found
}

/// The modules of the core: the folders below its src/.
fn modules() -> Vec<String> {
    let mut list: Vec<String> = fs::read_dir(crates().join("core/src"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    list.sort();
    list
}

/// The rules a file of the core breaks.
fn core_breaks(name: &str, code: &str, modules: &[String]) -> Vec<String> {
    let own = name.split('/').next().unwrap();
    let mut broken: Vec<String> = NOT_IN_CORE
        .iter()
        .filter(|(word, _)| code.contains(word))
        .map(|(word, instead)| format!("core/{name} uses {word}: {instead}"))
        .collect();
    for m in modules.iter().filter(|m| *m != own) {
        if code.contains(&format!("crate::{m}")) && name != "lib.rs" {
            broken.push(format!(
                "core/{name} reaches into {m}: modules do not know each other"
            ));
        }
    }
    broken
}

/// The rules a file of the server breaks.
fn server_breaks(name: &str, code: &str, modules: &[String]) -> Vec<String> {
    let mut broken = Vec::new();
    let mut check = |bad: bool, why: &str| {
        if bad {
            broken.push(format!("server/{name}: {why}"));
        }
    };
    let Some((own, adapter)) = name.split_once('/') else {
        // Files beside the modules: platform code and the wiring.
        check(
            code.contains("idp_api") && name != "lib.rs",
            "protobuf types stay in rpc.rs",
        );
        return broken;
    };
    check(
        code.contains("idp_api") && adapter != "rpc.rs",
        "protobuf types stay in rpc.rs",
    );
    check(
        code.contains("sqlx") && adapter != "pg.rs",
        "SQL stays in pg.rs",
    );
    for m in modules.iter().filter(|m| *m != own) {
        check(
            code.contains(&format!("crate::{m}")) || code.contains(&format!("idp_core::{m}")),
            &format!("a module does not reach into {m}"),
        );
    }
    for other in ["pg", "rpc", "webhook"] {
        check(
            code.contains(&format!("super::{other}"))
                || code.contains(&format!("crate::{own}::{other}")),
            "adapters of a module do not know each other",
        );
    }
    broken
}

#[test]
fn the_core_depends_on_nothing_that_does_input_or_output() {
    let manifest = fs::read_to_string(crates().join("core/Cargo.toml")).unwrap();
    let (_, rest) = manifest.split_once("[dependencies]").unwrap();
    let section = rest.split("\n[").next().unwrap();
    let named: Vec<&str> = section
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split(['.', ' ', '=']).next().unwrap())
        .collect();
    assert!(!named.is_empty());
    for name in named {
        assert!(
            CORE_CRATES.contains(&name),
            "idp-core depends on {name}: put it behind a port"
        );
    }
}

#[test]
fn every_file_keeps_to_its_place() {
    let modules = modules();
    let mut broken = Vec::new();
    for (name, code) in sources(&crates().join("core/src")) {
        broken.extend(core_breaks(&name, &code, &modules));
    }
    for (name, code) in sources(&crates().join("server/src")) {
        broken.extend(server_breaks(&name, &code, &modules));
    }
    assert!(broken.is_empty(), "\n{}", broken.join("\n"));
}

/// The rules themselves, so that nobody loosens them by accident.
#[test]
fn rules() {
    let modules = ["account".to_owned(), "tenant".to_owned()];
    let core = |name, code| core_breaks(name, code, &modules).is_empty();
    assert!(core("tenant/mod.rs", "use crate::kernel::Origin;"));
    assert!(!core("tenant/mod.rs", "use crate::account::Account;"));
    assert!(!core("tenant/mod.rs", "let now = Time::now_utc();"));
    assert!(!core("account/model.rs", "std::env::var(name)"));

    let server = |name, code| server_breaks(name, code, &modules).is_empty();
    assert!(server("tenant/pg.rs", "use sqlx::Row;"));
    assert!(!server("tenant/rpc.rs", "use sqlx::Row;"));
    assert!(server("tenant/rpc.rs", "use idp_api::v1 as pb;"));
    assert!(!server("tenant/pg.rs", "use idp_api::v1 as pb;"));
    assert!(!server("tenant/pg.rs", "use crate::account::pg::Store;"));
    assert!(!server("tenant/pg.rs", "use idp_core::account::Account;"));
    assert!(!server("tenant/rpc.rs", "use super::pg::Store;"));
    assert!(!server("config.rs", "use idp_api::v1 as pb;"));
    assert!(server("lib.rs", "use idp_api::v1::MeServiceExt;"));
}
