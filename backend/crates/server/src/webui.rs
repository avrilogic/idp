//! Serves the built web app. The build copies webui/build into dist/; only
//! dist/.gitkeep is checked in, so everything compiles without it.

use std::borrow::Cow;

use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rust_embed::{Embed, EmbeddedFile};
use sha2::{Digest, Sha256};

#[derive(Embed)]
#[folder = "dist"]
#[exclude = ".gitkeep"]
struct Dist;

/// Finds a file of the app by its path.
pub type Files = fn(&str) -> Option<(Cow<'static, [u8]>, String)>;

/// The built app, or nothing if there is none.
pub fn embedded() -> Option<Files> {
    Dist::get("index.html")?;
    Some(|path| {
        let EmbeddedFile { data, metadata } = Dist::get(path)?;
        Some((data, metadata.mimetype().to_owned()))
    })
}

/// What a page of the app may load: its own files and nothing else. A script
/// that somebody smuggles in does not run, since only those that were built in
/// are named, by their hash (T13). Styles may stand in the page: Svelte and the
/// components set them.
fn policy(page: &[u8]) -> String {
    // The browser hashes what it reads, and it reads no carriage return.
    let page = String::from_utf8_lossy(page).replace('\r', "");
    let inline = page.split("<script>").skip(1);
    let hashes = inline
        .filter_map(|s| s.split_once("</script>"))
        .map(|(s, _)| {
            let hash = STANDARD.encode(Sha256::digest(s));
            format!(" 'sha256-{hash}'")
        });
    format!(
        "default-src 'none'; script-src 'self'{}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; \
         form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        hashes.collect::<String>()
    )
}

/// Serves files and answers every other path with index.html, where the
/// app's router takes over.
pub fn serve(files: Files, method: &Method, path: &str) -> Response {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return (StatusCode::METHOD_NOT_ALLOWED, "method not allowed").into_response();
    }
    let path = path.trim_start_matches('/');
    let cache = if path.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let answer = |(data, mime): (Cow<'static, [u8]>, String), cache: &'static str| {
        let policy = (mime == "text/html").then(|| policy(&data));
        let headers = [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, cache.to_owned()),
        ];
        let policy = policy.map(|p| [(header::CONTENT_SECURITY_POLICY, p)]);
        (headers, policy, data).into_response()
    };
    if let Some(file) = files(path) {
        return answer(file, cache);
    }
    // A file of an older build: not the app, or the browser would read HTML
    // as a script.
    if path.starts_with("_app/") {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match files("index.html") {
        Some(file) => answer(file, "no-cache"),
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}
