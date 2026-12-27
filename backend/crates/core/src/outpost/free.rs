//! Paths that need no sign-in: a health check, an API with keys of its own.
//!
//! The app reads the address once more, in its own way. So a path counts as
//! free only if there are no two ways to read it (FR-406): nothing here cleans
//! an address, it refuses what would have to be cleaned.

/// Bytes of an address that is looked at. A longer one needs a sign-in.
const MAX_ADDRESS: usize = 4096;
const MAX_RULE: usize = 200;

/// A path that is free: `/health` alone, or `/api/*` for everything below.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Free(String);

impl Free {
    /// None: it cannot be a rule. Everything at once is none either: such a host
    /// needs no outpost.
    pub fn new(text: &str) -> Option<Free> {
        let text = text.trim();
        let path = text.strip_suffix('*').unwrap_or(text);
        let below = path.len() < text.len();
        let fits = plain(path).as_deref() == Some(path) && path.is_ascii();
        let whole = below && (path == "/" || !path.ends_with('/'));
        let odd = path.contains(['*', '?', '#', ' ']) || text.len() > MAX_RULE;
        (fits && !whole && !odd).then(|| Free(text.to_owned()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    fn has(&self, path: &str) -> bool {
        match self.0.strip_suffix('*') {
            Some(before) => path.starts_with(before),
            None => path == self.0,
        }
    }
}

/// Whether a request may go to the app without anybody being signed in.
/// `address` is what stands in the request: path and query, as they came.
pub fn is_free(rules: &[Free], address: &str) -> bool {
    let path = address.split('?').next().unwrap_or_default();
    match plain(path) {
        Some(path) if address.len() <= MAX_ADDRESS => rules.iter().any(|r| r.has(&path)),
        _ => false,
    }
}

/// The path with its escapes decoded once, if everybody reads it the same.
fn plain(path: &str) -> Option<String> {
    // Before decoding: these end a path or begin something else in it.
    if path.contains(['#', ';', '\\']) {
        return None;
    }
    let mut bytes = path.bytes();
    let mut read = Vec::with_capacity(path.len());
    while let Some(b) = bytes.next() {
        if b != b'%' {
            read.push(b);
            continue;
        }
        let mut hex = || char::from(bytes.next()?).to_digit(16);
        let (high, low) = (hex()?, hex()?);
        let b = u8::try_from(high * 16 + low).ok()?;
        // Some take an encoded slash for one, some do not; and what is still
        // encoded after this could be decoded once more.
        if b"/\\;%".contains(&b) {
            return None;
        }
        read.push(b);
    }
    // No bytes that are only nearly UTF-8: %c0%ae was a dot to somebody once.
    let read = String::from_utf8(read).ok()?;
    let mut parts = read.strip_prefix('/')?.split('/').peekable();
    while let Some(part) = parts.next() {
        // A slash at the very end is one; two beside each other are not.
        let empty = part.is_empty() && parts.peek().is_some();
        if empty || part == "." || part == ".." {
            return None;
        }
    }
    (!read.contains(char::is_control)).then_some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Vec<Free> {
        let all = ["/health", "/api/*", "/a b/x"];
        let all = all.iter().filter_map(|r| Free::new(r)).collect::<Vec<_>>();
        assert_eq!(all.len(), 2, "a space is no part of a rule");
        all
    }

    #[test]
    fn free_paths() {
        for free in [
            "/health",
            "/health?deep=1",
            "/health?x=/../admin",
            "/%68ealth",
            "/healt%68",
            "/api/",
            "/api/notes",
            "/api/notes/7/",
            "/api/notes%20of%20ada",
            "/api/%C3%BCbung",
            "/api/übung",
            "/api/a..b",
            "/api/...",
            "/api/x%3Fy",
        ] {
            assert!(is_free(&rules(), free), "{free}");
        }
    }

    /// FR-406, T22: whatever two programs could read in two ways needs a
    /// sign-in.
    #[test]
    fn nothing_else_is_free() {
        for closed in [
            // Something else.
            "",
            "/",
            "/admin",
            "/healthy",
            "/health/",
            "/health/x",
            "/Health",
            "/api",
            "/apikeys",
            "health",
            "https://app.example.test/health",
            // Up and down again.
            "/health/../admin",
            "/api/../admin",
            "/api/..",
            "/api/./x",
            "/admin/../health",
            "/admin/../api/x",
            "/api/%2e%2e/admin",
            "/api/%2E%2E/admin",
            "/api/.%2e/admin",
            "/api/%2e/x",
            "/%2e%2e/health",
            // Slashes that some join and some do not.
            "//health",
            "//admin/../health",
            "/api//admin",
            "/api//",
            "//evil.test/api/x",
            // Encoded slashes, and what is encoded twice.
            "/api/..%2Fadmin",
            "/api/..%2fadmin",
            "/api%2Fx",
            "/api/x%2Fy",
            "/api/%252e%252e/admin",
            "/api/%25",
            // Backslashes and what stands behind a semicolon.
            "/api\\..\\admin",
            "/api/..\\admin",
            "/api/%5c..%5cadmin",
            "/api/%5C",
            "/api/..;/admin",
            "/api/x;y=1",
            "/api/x%3by",
            "/health;.css",
            // Escapes that are none.
            "/api/%",
            "/api/%2",
            "/api/%zz",
            "/api/%2x",
            "/api/%+2e",
            "/health%",
            // Bytes that are no text.
            "/health%00",
            "/api/%0a",
            "/api/%0d%0aX-Idp-User:%20jean",
            "/api/\u{7f}",
            "/api/%c0%ae%c0%ae/admin",
            "/api/%ff",
            "/api/x#/../../admin",
        ] {
            assert!(!is_free(&rules(), closed), "{closed:?}");
        }
        let long = format!("/api/{}", "x".repeat(MAX_ADDRESS));
        assert!(!is_free(&rules(), &long));
        assert!(!is_free(&[], "/health"));
    }

    #[test]
    fn what_can_be_a_rule() {
        for good in ["/health", " /api/* ", "/.well-known/x", "/a/b/", "/a/b.c"] {
            assert_eq!(Free::new(good).unwrap().text(), good.trim());
        }
        for bad in [
            "", "*", "/*", "/api*", "health", "/a/*/b", "/a/../b", "//a", "/a?b", "/a#b", "/a%20b",
            "/ü", "/a;b", "/a b", "**",
        ] {
            assert!(Free::new(bad).is_none(), "{bad:?}");
        }
        assert!(Free::new(&format!("/{}", "x".repeat(MAX_RULE))).is_none());
        // The whole site alone is a page like any other.
        assert!(is_free(&[Free::new("/").unwrap()], "/?x"));
    }
}
