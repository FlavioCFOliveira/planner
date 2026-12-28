//! P4 `Origin` check of state-changing WEBSITE requests (CSRF step 3; security.md, CSRF;
//! layered-architecture.md P4).
//!
//! A WEBSITE `POST`, `PUT`, `PATCH` or `DELETE` must carry an `Origin` header equal to the
//! origin of `PLANNER_PUBLIC_URL`; a missing or different `Origin` is refused with 403
//! `CSRF_REJECTED`. The public origin is also the only accepted origin of the `HX-Current-URL`
//! that an unauthenticated htmx request is redirected to (security.md, WEBSITE sessions).
//! The `Host` header is never used (security.md, Reverse proxy and client address).

use std::fmt;

use axum::http::{HeaderMap, Method, header};

/// The origin (`scheme://host[:port]`) of `PLANNER_PUBLIC_URL`, in the serialisation of
/// RFC 6454 §6.2: scheme and host in lower case, the default port of the scheme omitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOrigin(String);

/// `PLANNER_PUBLIC_URL` is not an absolute `http` or `https` URL with a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOriginError(String);

impl fmt::Display for PublicOriginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not an absolute http(s) URL with a host: {:?}", self.0)
    }
}

impl std::error::Error for PublicOriginError {}

impl PublicOrigin {
    /// The origin of the absolute URL `url`.
    ///
    /// # Errors
    ///
    /// [`PublicOriginError`] when `url` is not an `http` or `https` URL with a host, or carries
    /// user information.
    pub fn from_url(url: &str) -> Result<Self, PublicOriginError> {
        split_origin(url)
            .map(|(origin, _)| Self(origin))
            .ok_or_else(|| PublicOriginError(url.to_owned()))
    }

    /// The serialised origin.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The same-origin path and query of `url` (an absolute URL such as `HX-Current-URL`): its
    /// path and query when its origin is this origin, otherwise `None`. A path starting with
    /// `//` or `/\`, which a browser would read as another host, is never returned.
    #[must_use]
    pub fn same_origin_path<'u>(&self, url: &'u str) -> Option<&'u str> {
        let (origin, rest) = split_origin(url)?;
        if origin != self.0 {
            return None;
        }
        let rest = rest.split('#').next().unwrap_or_default();
        if rest.starts_with("//") || rest.starts_with("/\\") {
            return None;
        }
        rest.starts_with('/').then_some(rest)
    }
}

/// Splits an absolute `http(s)` URL into its serialised origin and the rest (path, query and
/// fragment), or `None` when it is not one: the one normalisation of the business layer.
fn split_origin(url: &str) -> Option<(String, &str)> {
    planner_business_contracts::url::split_http_origin(url)
}

/// True for the methods that change state and pass the CSRF checks (security.md, CSRF).
#[must_use]
pub fn is_state_changing(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// P4: true when the request carries exactly one `Origin` header equal to `public`.
#[must_use]
pub fn origin_allowed(headers: &HeaderMap, public: &PublicOrigin) -> bool {
    let mut values = headers.get_all(header::ORIGIN).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return false;
    };
    value
        .to_str()
        .ok()
        .and_then(|origin| PublicOrigin::from_url(origin).ok())
        .is_some_and(|origin| origin == *public)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn public() -> PublicOrigin {
        PublicOrigin::from_url("https://Planner.Example.com/").unwrap()
    }

    #[test]
    fn origins_are_serialised() {
        assert_eq!(public().as_str(), "https://planner.example.com");
        for (url, origin) in [
            ("https://a.example:443/x", "https://a.example"),
            ("http://a.example:80", "http://a.example"),
            ("https://a.example:8443?q", "https://a.example:8443"),
            ("https://[::1]:8443/", "https://[::1]:8443"),
            ("https://[::1]/", "https://[::1]"),
        ] {
            assert_eq!(
                PublicOrigin::from_url(url).unwrap().as_str(),
                origin,
                "{url}"
            );
        }
        for url in [
            "ftp://a.example",
            "https://",
            "https://u:p@a.example/",
            "a.example",
            "https://a.example:x/",
        ] {
            assert!(PublicOrigin::from_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn same_origin_paths_only() {
        let public = public();
        for (url, path) in [
            (
                "https://planner.example.com/projects?x=1",
                Some("/projects?x=1"),
            ),
            ("https://PLANNER.example.com:443/a#frag", Some("/a")),
            ("https://planner.example.com", None),
            ("https://planner.example.com//evil.example/", None),
            ("https://planner.example.com/\\evil.example/", None),
            ("https://evil.example/projects", None),
            ("http://planner.example.com/projects", None),
            ("https://planner.example.com.evil.example/", None),
        ] {
            assert_eq!(public.same_origin_path(url), path, "{url}");
        }
    }

    #[test]
    fn origin_header_must_equal_the_public_origin() {
        let public = public();
        let check = |values: &[&str]| {
            let mut headers = HeaderMap::new();
            for value in values {
                headers.append(header::ORIGIN, HeaderValue::from_str(value).unwrap());
            }
            origin_allowed(&headers, &public)
        };
        assert!(check(&["https://planner.example.com"]));
        assert!(!check(&[]));
        assert!(!check(&["null"]));
        assert!(!check(&["https://evil.example"]));
        assert!(!check(&[
            "https://planner.example.com",
            "https://planner.example.com"
        ]));
    }

    #[test]
    fn state_changing_methods() {
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert!(is_state_changing(&method));
        }
        for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
            assert!(!is_state_changing(&method));
        }
    }
}
