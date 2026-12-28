//! Exit codes 0 and 2–9 (C5).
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
    /// A bulk operation, not refused as a whole, that refused at least one Work Item, and only
    /// that: some of the others may have changed (FR-CLI-025).
    WorkItemsRefused = 9,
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

#[cfg(test)]
mod tests {
    use super::Exit;

    /// Every status from 100 to 999 maps to the class of cli.md, Exit codes.
    #[test]
    fn every_status_class_maps_to_its_exit_code() {
        for status in 100_u16..1000 {
            let expected = match status {
                200..=299 => Exit::Success,
                401 => Exit::Auth,
                403 => Exit::Permission,
                404 => Exit::NotFound,
                409 => Exit::Conflict,
                408 | 429 => Exit::Network,
                // 400, 413, 422 and every other 4xx: the server refused the input.
                400..=499 => Exit::Usage,
                // 1xx, 3xx (redirects are not followed), 5xx and anything else.
                _ => Exit::Network,
            };
            assert_eq!(Exit::from_http(status), expected, "status {status}");
        }
    }

    #[test]
    fn named_statuses_of_the_table() {
        let table = [
            (100, 7),
            (101, 7),
            (200, 0),
            (201, 0),
            (204, 0),
            (301, 7),
            (302, 7),
            (304, 7),
            (307, 7),
            (308, 7),
            (400, 2),
            (401, 3),
            (403, 4),
            (404, 5),
            (405, 2),
            (408, 7),
            (409, 6),
            (410, 2),
            (413, 2),
            (415, 2),
            (422, 2),
            (429, 7),
            (500, 7),
            (502, 7),
            (503, 7),
            (504, 7),
            (0, 7),
            (999, 7),
        ];
        for (status, code) in table {
            assert_eq!(Exit::from_http(status).code(), code, "status {status}");
        }
    }

    #[test]
    fn numeric_codes_are_0_and_2_to_9() {
        let all = [
            Exit::Success,
            Exit::Usage,
            Exit::Auth,
            Exit::Permission,
            Exit::NotFound,
            Exit::Conflict,
            Exit::Network,
            Exit::Local,
            Exit::WorkItemsRefused,
        ];
        let codes: Vec<u8> = all.iter().map(|e| e.code()).collect();
        assert_eq!(codes, [0, 2, 3, 4, 5, 6, 7, 8, 9]);
    }
}
