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
    /// Parse error; 400, 413, 422; a non-`https`, non-loopback server URL.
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
    /// settable, local I/O error.
    Local = 8,
}

impl Exit {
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
