//! Exit codes 0 and 2–8 (C5).
//!
//! An agent branches on the class of failure without parsing output
//! (docs/technical-spec/cli.md#exit-codes).

use std::process::ExitCode;

/// The process exit status of one `planner` run (cli.md, Exit codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// 2xx.
    Success = 0,
    /// Parse error; 400, 413, 422; a server URL that is not a URL or is neither `https` nor
    /// `http` on a loopback host.
    Usage = 2,
    /// 401; no token configured.
    Auth = 3,
    /// 403.
    Permission = 4,
    /// 404.
    NotFound = 5,
    /// 409: business rule or conflict.
    Conflict = 6,
    /// Connection failure, timeout, 408, 429, 5xx.
    Network = 7,
    /// Local failure: configuration unreadable or invalid, permissions too open or not
    /// settable, no server URL configured, local I/O error.
    Local = 8,
}

impl Exit {
    /// The exit code of an HTTP response status (cli.md, Exit codes).
    ///
    /// Statuses the table does not name: other 4xx → 2 (the server refused the input), and
    /// 1xx, 3xx (redirects are not followed) and anything else → 7 (user decision
    /// 2026-12-04).
    #[must_use]
    pub const fn from_http(status: u16) -> Self {
        match status {
            200..=299 => Self::Success,
            401 => Self::Auth,
            403 => Self::Permission,
            404 => Self::NotFound,
            409 => Self::Conflict,
            408 | 429 => Self::Network,
            400..=499 => Self::Usage,
            _ => Self::Network,
        }
    }

    /// The numeric exit code.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        ExitCode::from(exit.code())
    }
}
