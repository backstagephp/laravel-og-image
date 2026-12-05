//! Checking the signature of a signed URL outside a request, such as one found by crawling.
//!
//! During a request, `Request::has_valid_signature` checks the URL the request arrived at. A
//! queued job or a console command has no request, so this checks a URL the way the framework
//! checks a request: an HMAC-SHA256 of the URL without its `signature`, under the application's
//! current or a previous `APP_KEY`.

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

const SIGNATURE: &str = "signature";
const EXPIRES: &str = "expires";

/// Whether the application signed `url` (with [`laravel::url::signed_route`], for instance), and
/// the signature hasn't expired.
#[must_use]
pub fn has_valid_signature(url: &str) -> bool {
    let app = &laravel::config().app;
    let keys: Vec<&[u8]> = app
        .key
        .iter()
        .chain(&app.previous_keys)
        .map(String::as_bytes)
        .filter(|key| !key.is_empty())
        .collect();

    verify(url, &keys, &app.signed_url_ignore, SystemTime::now())
}

/// Checks `url` against the keys, leaving the `ignore` parameters out.
pub(crate) fn verify(url: &str, keys: &[&[u8]], ignore: &[String], now: SystemTime) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }

    // The origin without a default port, as the framework normalizes it...
    let origin = parsed.origin().ascii_serialization().to_ascii_lowercase();

    // The query string exactly as it is in the URL: it's signed as written, never re-encoded...
    let without_fragment = url.split_once('#').map_or(url, |(url, _)| url);
    let query = without_fragment
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default();

    let mut signatures = Vec::new();
    let mut expires = Vec::new();
    let mut signed = Vec::new();

    for part in query.split('&') {
        let (name, value) = decode(part);

        match name.as_str() {
            SIGNATURE => signatures.push(value),
            EXPIRES => {
                expires.push(value);
                signed.push(part);
            }
            name if ignore.iter().any(|ignored| ignored == name) => {}
            _ => signed.push(part),
        }
    }

    let ([signature], [] | [_]) = (signatures.as_slice(), expires.as_slice()) else {
        return false;
    };
    let Ok(signature) = hex::decode(signature) else {
        return false;
    };

    let mut payload = format!("{origin}{}", parsed.path()).trim_end_matches('/').to_owned();
    let signed = signed.join("&");
    if !signed.is_empty() {
        payload.push('?');
        payload.push_str(&signed);
    }

    let valid = keys.iter().any(|key| {
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
        mac.update(payload.as_bytes());
        mac.verify_slice(&signature).is_ok()
    });

    if !valid {
        return false;
    }

    match expires.first().map(|expires| expires.parse::<u64>()) {
        None => true,
        Some(Ok(expires)) => now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs()) <= expires,
        Some(Err(_)) => false,
    }
}

fn decode(part: &str) -> (String, String) {
    url::form_urlencoded::parse(part.as_bytes())
        .next()
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .unwrap_or_default()
}
