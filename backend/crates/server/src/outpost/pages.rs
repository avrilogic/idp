//! The few pages that an outpost shows itself. They need nothing from anywhere.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

const STYLE: &str = "body{font:16px/1.5 system-ui,sans-serif;margin:0;min-height:100vh;display:grid;\
     place-items:center;background:Canvas;color:CanvasText;color-scheme:light dark}\
     main{max-width:26rem;padding:2rem}h1{font-size:1.4rem;margin:0 0 .5rem}p{margin:0 0 1.5rem}\
     a,button{font:inherit;display:inline-block;padding:.5rem 1rem;border:1px solid;border-radius:.5rem;\
     background:none;color:inherit;text-decoration:none;cursor:pointer}";

/// What somebody can do next.
pub enum Next<'a> {
    Nothing,
    /// A link: its text and where it goes.
    Go(&'a str, &'a str),
    /// A button that sends the page to itself.
    Do(&'a str),
}

fn safe(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn page(status: StatusCode, title: &str, text: &str, next: &Next<'_>) -> Response {
    let next = match next {
        Next::Nothing => String::new(),
        Next::Go(word, to) => format!("<a href=\"{}\">{}</a>", safe(to), safe(word)),
        Next::Do(word) => format!(
            "<form method=\"post\"><button>{}</button></form>",
            safe(word)
        ),
    };
    let (title, text) = (safe(title), safe(text));
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title>\
         <style>{STYLE}</style></head><body><main><h1>{title}</h1><p>{text}</p>{next}</main></body></html>"
    );
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (
            header::CONTENT_SECURITY_POLICY,
            // Not form-action: browsers would hold back the way to idp behind it.
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
    ];
    (status, headers, html).into_response()
}

pub fn away() -> Response {
    let mut res = page(
        StatusCode::SERVICE_UNAVAILABLE,
        "The identity service is away",
        "Nobody can sign in at the moment. Try again in a minute.",
        &Next::Nothing,
    );
    let headers = res.headers_mut();
    headers.insert(header::RETRY_AFTER, header::HeaderValue::from_static("30"));
    res
}
