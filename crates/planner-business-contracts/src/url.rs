//! The normalisation of an absolute `http(s)` URL, shared by the Authentication unit, which
//! compares the `redirect_uri` of a CLI login, and by the `Origin` check of the WEBSITE (P4).

/// The origin of an absolute `http` or `https` URL in the serialisation of RFC 6454 §6.2, and
/// the rest of the URL (path, query and fragment, unchanged): scheme and host lower-cased, the
/// default port of the scheme (`:443` for `https`, `:80` for `http`) removed (RFC 3986
/// §6.2.2.1, §6.2.3). `None` when `url` is not such a URL: another scheme, no host, user
/// information, or a port that is not decimal digits.
///
/// The one normalisation of the public URL of planner, its origin (security.md, CSRF) and the
/// pasted-code `redirect_uri` of the CLI login (security.md, Authorization request; U,
/// 2026-12-04).
#[must_use]
pub fn split_http_origin(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "https" => "443",
        "http" => "80",
        _ => return None,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let authority = authority.to_ascii_lowercase();
    let (host, port) = match authority.rsplit_once(':') {
        // A port, not the inside of an IPv6 literal.
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority.as_str(), None),
    };
    if host.is_empty() {
        return None;
    }
    let origin = match port {
        None | Some("") => format!("{scheme}://{host}"),
        Some(port) if port == default_port => format!("{scheme}://{host}"),
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{scheme}://{host}:{port}")
        }
        Some(_) => return None,
    };
    Some((origin, tail))
}

/// `url` normalised by [`split_http_origin`]: its origin followed by its path, query and
/// fragment unchanged (the path is kept as it is, case and trailing slash included).
#[must_use]
pub fn normalise_http_url(url: &str) -> Option<String> {
    split_http_origin(url).map(|(origin, rest)| format!("{origin}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_and_host_are_lower_cased_and_the_default_port_removed() {
        for (input, expected) in [
            (
                "https://Planner.Example.ORG/oauth/code",
                "https://planner.example.org/oauth/code",
            ),
            (
                "HTTPS://planner.example.org:443/oauth/code",
                "https://planner.example.org/oauth/code",
            ),
            (
                "http://127.0.0.1:80/oauth/code",
                "http://127.0.0.1/oauth/code",
            ),
            (
                "http://127.0.0.1:8080/oauth/code",
                "http://127.0.0.1:8080/oauth/code",
            ),
            (
                "https://planner.example.org:8443",
                "https://planner.example.org:8443",
            ),
            ("https://[::1]:443/x", "https://[::1]/x"),
            ("https://[::1]/x", "https://[::1]/x"),
            // The path is kept: case and trailing slash.
            (
                "https://h.example/Prefix/oauth/code/",
                "https://h.example/Prefix/oauth/code/",
            ),
        ] {
            assert_eq!(
                normalise_http_url(input).as_deref(),
                Some(expected),
                "{input}"
            );
        }
        for bad in [
            "ftp://h.example/",
            "h.example/oauth/code",
            "https:///oauth/code",
            "https://user@h.example/",
            "https://h.example:44a/",
            "https://:443/",
        ] {
            assert_eq!(normalise_http_url(bad), None, "{bad}");
        }
    }
}
