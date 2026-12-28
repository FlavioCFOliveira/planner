//! P6 parsing of the HTTP request and the `Authorization` header.

use axum::extract::{MatchedPath, Query};
use axum::http::Method;
use axum::http::request::Parts;

/// Refuses the query string of a request whose route takes none: `taking` names, by method and
/// template, the routes that take one, whose handlers refuse what they do not know (FR-PLT-034,
/// FR-PLT-035: the same on the WEBSITE and on the WEB API). axum answers a `HEAD` with the handler of
/// the `GET`.
///
/// # Errors
///
/// The detail of the 400 `INVALID_REQUEST`, which names the parameter.
pub fn no_parameter(parts: &Parts, taking: &[(&str, &str)]) -> Result<(), String> {
    let method = if parts.method == Method::HEAD {
        &Method::GET
    } else {
        &parts.method
    };
    let route = parts
        .extensions
        .get::<MatchedPath>()
        .map(|path| (method.as_str(), path.as_str()));
    if route.is_some_and(|route| taking.contains(&route)) {
        return Ok(());
    }
    let Query(pairs) = Query::<Vec<(String, String)>>::try_from_uri(&parts.uri)
        .map_err(|rejection| rejection.body_text())?;
    pairs.first().map_or(Ok(()), |(name, _)| {
        Err(format!("The parameter `{name}` does not exist here."))
    })
}
