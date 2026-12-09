//! `Caller`: who acts, a session user or a token with its id, kind, user and device
//! (layered-architecture.md Contracts; security.md, Authorisation).
//!
//! A `Caller` is built only by the business layer: the Authentication unit when it
//! authenticates a session or a token. The presentation layer obtains it from
//! `IAuthenticationService` and passes it unchanged to every other operation; it never
//! constructs one (layered-architecture.md Contracts). The type has no public field. Its
//! constructors are public only because the business implementation lives in another crate
//! (`planner-business`) and the test fakes in `planner-testkit` (LA24).
//!
//! A `Caller` records who acts, not what they may do: the administrator status and the roles
//! are evaluated per request by the business layer (security.md, Authorisation), and a write
//! repeats the check under locks (data-integrity-and-concurrency.md, Permission check in
//! writes).

use planner_domain::enums::TokenKind;
use planner_domain::ids::{TokenId, UserId};
use planner_domain::values::{CliDeviceId, DeviceId, SessionIdHash};

/// Who performs an operation (layered-architecture.md Contracts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    identity: Identity,
}

/// The two kinds of caller (security.md, Authorisation).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Identity {
    /// A WEBSITE session (security.md, Website sessions).
    Session {
        /// The session user.
        user: UserId,
        /// The stored key of the session, for logout (security.md, Website sessions).
        session: SessionIdHash,
    },
    /// A token presented to `/api/v1` (security.md, Request authentication). It carries no
    /// grant: its permissions are the user's roles at each request (FR-AUTH-008).
    Token {
        /// The user who created the token by logging in (BR-AUTH-002).
        user: UserId,
        /// The token.
        token: TokenId,
        /// The kind of the token (FR-AUTH-062).
        kind: TokenKind,
        /// The `DEVICE-ID` the token is bound to (FR-AUTH-009, FR-AUTH-010).
        device: CliDeviceId,
    },
}

impl Caller {
    /// A session caller: the session `user` and the stored key of the session. Built only by
    /// the Authentication unit (layered-architecture.md Contracts).
    #[must_use]
    pub const fn session(user: UserId, session: SessionIdHash) -> Self {
        Self {
            identity: Identity::Session { user, session },
        }
    }

    /// A token caller: the token's `user`, the token, its `kind` and its `device`. Built only
    /// by the Authentication unit (layered-architecture.md Contracts).
    #[must_use]
    pub const fn token(user: UserId, token: TokenId, kind: TokenKind, device: CliDeviceId) -> Self {
        Self {
            identity: Identity::Token {
                user,
                token,
                kind,
                device,
            },
        }
    }

    /// The user who acts, to whom every change is attributed (BR-ACC-002, BR-AUTH-002).
    #[must_use]
    pub const fn user(&self) -> UserId {
        match &self.identity {
            Identity::Session { user, .. } | Identity::Token { user, .. } => *user,
        }
    }

    /// True for a WEBSITE session caller.
    #[must_use]
    pub const fn is_session(&self) -> bool {
        matches!(self.identity, Identity::Session { .. })
    }

    /// The `DEVICE-ID` of the request: `GUI` for a session, the token's device otherwise
    /// (FR-AUD-005, FR-AUTH-015, BR-AUTH-001).
    #[must_use]
    pub fn device(&self) -> DeviceId {
        match &self.identity {
            Identity::Session { .. } => DeviceId::Gui,
            Identity::Token { device, .. } => DeviceId::Device(device.clone()),
        }
    }

    /// The stored key of the session of a session caller; `None` for a token caller.
    #[must_use]
    pub const fn session_id_hash(&self) -> Option<&SessionIdHash> {
        match &self.identity {
            Identity::Session { session, .. } => Some(session),
            Identity::Token { .. } => None,
        }
    }

    /// The token of a token caller; `None` for a session caller.
    #[must_use]
    pub const fn token_id(&self) -> Option<TokenId> {
        match &self.identity {
            Identity::Token { token, .. } => Some(*token),
            Identity::Session { .. } => None,
        }
    }

    /// The kind of the token of a token caller (FR-AUTH-062); `None` for a session caller.
    #[must_use]
    pub const fn token_kind(&self) -> Option<TokenKind> {
        match &self.identity {
            Identity::Token { kind, .. } => Some(*kind),
            Identity::Session { .. } => None,
        }
    }
}
