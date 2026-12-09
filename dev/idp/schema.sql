-- Schema of the resoc identity provider 0.2.0: db/schema.sql of its release commit bac95d1,
-- copied unchanged below this header. Loaded by dev/compose.yaml (service idp-mariadb, first
-- start) and by the OIDC test fixture of planner-testkit. Replace it together with the image tag.

-- Application schema of the IDP.
--
-- The tables that support registration, login, authentication, authorisation,
-- and BACKOFFICE administration, as specified in
-- docs/technical-spec/data-model.md, which is the source of truth: a change
-- starts there. tpl generates the data layer (crates/idp-data) from this
-- schema (ADR-002).
--
-- Re-runnable: drops its own tables (children first) and recreates them, then
-- seeds the reserved role `admin`. Every row is lost.
--
-- Charset and collation are inherited from the database (utf8mb4), except
-- where the specification states them: text key columns have a binary
-- collation, which the templates require.
--
-- Column defaults are declared only for the settings of a client, so that a
-- client written by SQL gets the secure value (the generated data layer
-- writes every column); no foreign key has an ON UPDATE clause (the default,
-- RESTRICT, applies), no column has ON UPDATE, and there are no triggers. The session setting below keeps TIMESTAMP columns free of
-- implicit defaults and of ON UPDATE CURRENT_TIMESTAMP, whatever the
-- server's default.

SET SESSION explicit_defaults_for_timestamp = ON;

DROP TABLE IF EXISTS pushed_request;
DROP TABLE IF EXISTS used_jti;
DROP TABLE IF EXISTS access_revocation;
DROP TABLE IF EXISTS consent;
DROP TABLE IF EXISTS recovery_code;
DROP TABLE IF EXISTS email_token;
-- A table of the schema before sprint 7 (task #120), dropped so that this
-- file still runs over such a database: it references refresh_family.
DROP TABLE IF EXISTS refresh_token;
DROP TABLE IF EXISTS refresh_family;
DROP TABLE IF EXISTS authorization_code;
DROP TABLE IF EXISTS backoffice_session;
DROP TABLE IF EXISTS sso_session;
DROP TABLE IF EXISTS client_post_logout_redirect_uri;
DROP TABLE IF EXISTS client_redirect_uri;
DROP TABLE IF EXISTS client;
DROP TABLE IF EXISTS account_role;
DROP TABLE IF EXISTS role;
DROP TABLE IF EXISTS account;

-- 1. Accounts; `id` is the OIDC `sub`.
CREATE TABLE account (
    id              UUID                NOT NULL,
    email           VARCHAR(254)        COLLATE utf8mb4_bin NOT NULL,
    email_verified  BOOLEAN             NOT NULL,
    -- The OIDC `name` claim (scope `profile`), optional: NULL until the
    -- owner sets it on the account page. NFC, trimmed, 1 to 100
    -- characters, no control, separator or bidirectional control
    -- character (task #140).
    name            VARCHAR(100)        NULL,
    password_hash   VARCHAR(128)        CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    totp_secret     BINARY(49)          NULL,
    totp_last_step  INT UNSIGNED        NULL,
    -- The brute-force lock of FRONTEND sign-in: consecutive failures and
    -- the end of the lock.
    failed_logins   TINYINT UNSIGNED    NOT NULL,
    locked_until    TIMESTAMP           NULL,
    -- The same for BACKOFFICE sign-in, apart: failures in one application
    -- never lock the other (task #213).
    backoffice_failed_logins TINYINT UNSIGNED NOT NULL,
    backoffice_locked_until  TIMESTAMP  NULL,
    disabled        BOOLEAN             NOT NULL,
    -- The access tokens of the account issued until then, for every
    -- client, are revoked: set by a password change or reset, after
    -- their other locks; never moves back. Checked by userinfo.
    access_revoked_at TIMESTAMP(6)      NULL,
    created_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (id),
    UNIQUE KEY uk_account_email (email),
    -- Purge of never-verified accounts.
    KEY ix_account_email_verified_created_at (email_verified, created_at)
) ENGINE=InnoDB;

-- 2. Global roles; `admin` is reserved.
CREATE TABLE role (
    name            VARCHAR(32)         CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    description     VARCHAR(255)        NOT NULL,
    PRIMARY KEY (name)
) ENGINE=InnoDB;

-- 3. Roles held by accounts.
CREATE TABLE account_role (
    account_id      UUID                NOT NULL,
    role            VARCHAR(32)         CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    granted_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (account_id, role),
    KEY ix_account_role_role (role),
    CONSTRAINT fk_account_role_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE,
    -- An assigned role cannot be deleted.
    CONSTRAINT fk_account_role_role FOREIGN KEY (role)
        REFERENCES role (name) ON DELETE RESTRICT
) ENGINE=InnoDB;

-- 4. OAuth clients; `secret_hash` and `jwks` both NULL mean a public client.
CREATE TABLE client (
    id              UUID                NOT NULL,
    name            VARCHAR(100)        NOT NULL,
    secret_hash     BINARY(32)          NULL,
    -- The scopes the client may request (ASVS 5.0.0 10.4.11).
    allowed_scopes  SET('openid', 'email', 'roles', 'offline_access', 'profile') NOT NULL,
    -- PKCE required on every authorization request (ASVS 5.0.0 10.4.6);
    -- only a confidential client may go without (RFC 9700 §2.1.1).
    require_pkce    BOOLEAN             NOT NULL DEFAULT TRUE,
    -- The algorithm of the client's ID tokens (OIDC Dynamic Client
    -- Registration 1.0 §2); access tokens are always ES256.
    id_token_signed_response_alg ENUM('ES256', 'RS256') NOT NULL DEFAULT 'ES256',
    -- The client's public keys, a JWK Set (RFC 7517 §5; RFC 7591 §2
    -- `jwks`): set, the client authenticates with `private_key_jwt` only
    -- (RFC 7523; OIDC Core 1.0 §9), and `secret_hash` is not used. ES256
    -- (P-256) and RS256 (2048 to 4096 bits) keys; checked by the business
    -- layer at each authentication (task #143). JSON: LONGTEXT with a
    -- `json_valid` CHECK.
    jwks            JSON                NULL,
    -- DPoP required on every token request (RFC 9449 §5.2
    -- `dpop_bound_access_tokens`; task #141): a request without a DPoP
    -- proof is refused. FALSE: DPoP is optional.
    require_dpop    BOOLEAN             NOT NULL DEFAULT FALSE,
    -- Pushed authorization requests required (RFC 9126 §6
    -- `require_pushed_authorization_requests`; task #142): a request not
    -- pushed to /par is refused. FALSE: PAR is optional.
    require_par     BOOLEAN             NOT NULL DEFAULT FALSE,
    PRIMARY KEY (id),
    -- A client without a secret or keys is public: PKCE is required.
    CONSTRAINT ck_client_public_requires_pkce
        CHECK (secret_hash IS NOT NULL OR jwks IS NOT NULL OR require_pkce)
) ENGINE=InnoDB;

-- 5. Redirect URIs of a client, matched exactly.
CREATE TABLE client_redirect_uri (
    client_id       UUID                NOT NULL,
    uri             VARCHAR(512)        CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    any_port        BOOLEAN             NOT NULL,
    PRIMARY KEY (client_id, uri),
    CONSTRAINT fk_client_redirect_uri_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 5b. Post-logout redirect URIs of a client (RP-Initiated Logout 1.0 §3.1),
--     matched exactly.
CREATE TABLE client_post_logout_redirect_uri (
    client_id       UUID                NOT NULL,
    uri             VARCHAR(512)        CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    PRIMARY KEY (client_id, uri),
    CONSTRAINT fk_client_post_logout_redirect_uri_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 6. SSO sessions; `id` is the SHA-256 of the cookie token.
CREATE TABLE sso_session (
    id              BINARY(32)          NOT NULL,
    account_id      UUID                NOT NULL,
    -- The application the session signs in to (task #149): a session of
    -- one is never accepted by the other (ADR-014 D1).
    audience        ENUM('frontend', 'backoffice') NOT NULL,
    auth_time       TIMESTAMP           NOT NULL,
    -- The sign-in methods, as RFC 8176 `amr` values: `pwd`; `pwd,otp,mfa`
    -- with TOTP; `pwd,mfa` with a recovery code (task #103).
    amr             SET('pwd', 'otp', 'mfa') NOT NULL,
    -- The browser and operating system the session was opened from, as a
    -- label of a fixed vocabulary derived from the User-Agent header, such
    -- as `Firefox on Linux`; never the header itself. NULL: no header, or
    -- neither known (task #176).
    device          VARCHAR(32)         CHARACTER SET ascii NULL,
    -- Last request seen, written at most once a minute: idle timeout.
    last_seen       TIMESTAMP           NOT NULL,
    expires_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (id),
    KEY ix_sso_session_account (account_id),
    KEY ix_sso_session_expires_at (expires_at),
    CONSTRAINT fk_sso_session_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 6b. The record that BACKOFFICE opened a session of audience 'backoffice'
--     (task #215): BACKOFFICE accepts such a session only with its record,
--     naming the same account. Only BACKOFFICE's database account may insert
--     it; FRONTEND's, which writes sso_session for its own sessions, cannot,
--     so it cannot mint a BACKOFFICE session. The foreign key's default
--     ON UPDATE RESTRICT keeps the session's id from changing under its
--     record; ON DELETE CASCADE removes the record with its session, whoever
--     deletes it, with no privilege on this table.
CREATE TABLE backoffice_session (
    id              BINARY(32)          NOT NULL,
    -- No foreign key: removed with its sso_session row, which references
    -- the account.
    account_id      UUID                NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT fk_backoffice_session_sso_session FOREIGN KEY (id)
        REFERENCES sso_session (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 7. Authorization codes; `id` is the SHA-256 of the code.
CREATE TABLE authorization_code (
    id              BINARY(32)          NOT NULL,
    client_id       UUID                NOT NULL,
    account_id      UUID                NOT NULL,
    redirect_uri    VARCHAR(512)        CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    -- NULL: the request carried no PKCE challenge.
    code_challenge  BINARY(32)          NULL,
    nonce           VARCHAR(255)        CHARACTER SET ascii NULL,
    scope           SET('openid', 'email', 'roles', 'offline_access', 'profile') NOT NULL,
    -- The claims requested with the `claims` parameter (OIDC Core 1.0
    -- §5.5) and honoured, for userinfo and for the ID token (task #144).
    userinfo_claims SET('name', 'email', 'email_verified', 'roles') NOT NULL,
    id_token_claims SET('name', 'email', 'email_verified', 'roles') NOT NULL,
    auth_time       TIMESTAMP           NOT NULL,
    -- The session's sign-in methods (`sso_session.amr`).
    amr             SET('pwd', 'otp', 'mfa') NOT NULL,
    used            BOOLEAN             NOT NULL,
    -- No foreign key: only read with the row.
    family_id       UUID                NULL,
    expires_at      TIMESTAMP           NOT NULL,
    -- The `dpop_jkt` of the request (RFC 9449 §10; task #141): the SHA-256
    -- JWK thumbprint (RFC 7638) of the only DPoP key that may redeem the
    -- code. NULL: not bound.
    dpop_jkt        BINARY(32)          NULL,
    PRIMARY KEY (id),
    KEY ix_authorization_code_client (client_id),
    -- Revocation per account and client (DELETE ... WHERE account_id = ?
    -- AND client_id = ? AND used = ?: a grant revocation keeps the used
    -- codes, for replay detection); its first column serves the account's
    -- foreign key.
    KEY ix_authorization_code_account_client_used (account_id, client_id, used),
    KEY ix_authorization_code_expires_at (expires_at),
    CONSTRAINT fk_authorization_code_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE,
    CONSTRAINT fk_authorization_code_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 8. Refresh families: one row per grant. A refresh token is the family's
--    id followed by a 256-bit secret; only the current secret's digest is
--    stored: any other token of the family is a reuse (task #120).
CREATE TABLE refresh_family (
    id              UUID                NOT NULL,
    account_id      UUID                NOT NULL,
    client_id       UUID                NOT NULL,
    scope           SET('openid', 'email', 'roles', 'offline_access', 'profile') NOT NULL,
    -- The code's requested claims (task #144).
    userinfo_claims SET('name', 'email', 'email_verified', 'roles') NOT NULL,
    id_token_claims SET('name', 'email', 'email_verified', 'roles') NOT NULL,
    auth_time       TIMESTAMP           NOT NULL,
    -- The code's sign-in methods (`authorization_code.amr`).
    amr             SET('pwd', 'otp', 'mfa') NOT NULL,
    -- SHA-256 of the secret of the current refresh token; replaced by
    -- every rotation.
    token_hash      BINARY(32)          NOT NULL,
    expires_at      TIMESTAMP           NOT NULL,
    -- The SHA-256 JWK thumbprint (RFC 7638) of the DPoP key a public
    -- client's refresh tokens are bound to (RFC 9449 §5; task #141).
    -- NULL: not bound (always for a confidential client).
    dpop_jkt        BINARY(32)          NULL,
    PRIMARY KEY (id),
    -- Revocation per account and client; its first column serves the
    -- account's foreign key.
    KEY ix_refresh_family_account_client (account_id, client_id),
    KEY ix_refresh_family_client (client_id),
    KEY ix_refresh_family_expires_at (expires_at),
    CONSTRAINT fk_refresh_family_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE,
    CONSTRAINT fk_refresh_family_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 10. Email tokens; `id` is the SHA-256 of the emailed token.
CREATE TABLE email_token (
    id              BINARY(32)          NOT NULL,
    account_id      UUID                NOT NULL,
    purpose         ENUM('verify_email', 'reset_password', 'change_email') NOT NULL,
    new_email       VARCHAR(254)        COLLATE utf8mb4_bin NULL,
    expires_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (id),
    KEY ix_email_token_account (account_id),
    KEY ix_email_token_expires_at (expires_at),
    CONSTRAINT fk_email_token_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 11. TOTP recovery codes; `code_hash` is the SHA-256 of the code.
CREATE TABLE recovery_code (
    account_id      UUID                NOT NULL,
    slot            TINYINT UNSIGNED    NOT NULL,
    code_hash       BINARY(32)          NOT NULL,
    PRIMARY KEY (account_id, slot),
    CONSTRAINT fk_recovery_code_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 12. Consents stored for confidential clients (ASVS 5.0.0 10.7.1): the
--     scopes an account allowed a client; a request within them skips the
--     consent page. Revoked on the account page (10.7.3).
CREATE TABLE consent (
    account_id      UUID                NOT NULL,
    client_id       UUID                NOT NULL,
    scopes          SET('openid', 'email', 'roles', 'offline_access', 'profile') NOT NULL,
    -- The claims allowed through the `claims` parameter (task #144).
    claims          SET('name', 'email', 'email_verified', 'roles') NOT NULL,
    granted_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (account_id, client_id),
    KEY ix_consent_client (client_id),
    CONSTRAINT fk_consent_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE,
    CONSTRAINT fk_consent_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 13. Revocation marks of access tokens (task #102): userinfo refuses an
--     access token of the account and client whose `iat` is not after
--     `revoked_at` (microseconds, the database clock). Written, only
--     forward, in the transaction of a code reuse (RFC 6749 §4.1.2), a
--     refresh-token reuse, a grant revocation, a consent revocation and a
--     redemption that evicts a family at the account's cap (task #121),
--     after their other locks: lock order account (shared), consent,
--     authorization_code, refresh_family, access_revocation (task #114).
--     Never purged: one row per pair, harmless once older than the
--     access-token lifetime.
CREATE TABLE access_revocation (
    account_id      UUID                NOT NULL,
    client_id       UUID                NOT NULL,
    revoked_at      TIMESTAMP(6)        NOT NULL,
    PRIMARY KEY (account_id, client_id),
    KEY ix_access_revocation_client (client_id),
    CONSTRAINT fk_access_revocation_account FOREIGN KEY (account_id)
        REFERENCES account (id) ON DELETE CASCADE,
    CONSTRAINT fk_access_revocation_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- 14. JWT identifiers already used, to refuse a replayed JWT (task #143):
--     `kind` is the namespace (`client_assertion`: a `private_key_jwt`
--     client assertion, RFC 7523 §3, OIDC Core 1.0 §9; `dpop_proof`: a
--     DPoP proof, RFC 9449 §11.1, task #141); `digest` the SHA-256 of the
--     namespace's scope (the client id's 16 bytes; the proof key's 32-byte
--     JWK thumbprint) and the `jti`. Kept until `expires_at`, the end of
--     the JWT's acceptance plus twice the clock skew, then purged (KEY
--     (expires_at)). A use is one INSERT: a duplicate key is a replay.
CREATE TABLE used_jti (
    kind            ENUM('client_assertion', 'dpop_proof') CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    digest          BINARY(32)          NOT NULL,
    expires_at      TIMESTAMP           NOT NULL,
    PRIMARY KEY (kind, digest),
    KEY ix_used_jti_expires_at (expires_at)
) ENGINE=InnoDB;

-- 15. Pushed authorization requests (RFC 9126; task #142): `id` is the
--     SHA-256 of the 256-bit token of the `request_uri`
--     (`urn:ietf:params:oauth:request_uri:<token>`); `parameters` the
--     authorization request's parameters, form-urlencoded (every byte but
--     the unreserved ones percent-encoded), as the provider accepted them;
--     `source` the client address that stored it (an IPv4 address mapped
--     to IPv6, or an IPv6 /64 prefix), counted per source (KEY (source))
--     and per client to bound the rows each one holds; `deadline` the end
--     of the request's whole life, which a request pushed again while it
--     waits (sign-in, consent) keeps: no `expires_at` is ever later. Single
--     use: deleted when used, or purged once `expires_at` passes (KEY
--     (expires_at)).
CREATE TABLE pushed_request (
    id              BINARY(32)          NOT NULL,
    client_id       UUID                NOT NULL,
    source          INET6               NOT NULL,
    parameters      TEXT                CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    expires_at      TIMESTAMP           NOT NULL,
    deadline        TIMESTAMP           NOT NULL,
    PRIMARY KEY (id),
    KEY ix_pushed_request_client (client_id),
    KEY ix_pushed_request_source (source),
    KEY ix_pushed_request_expires_at (expires_at),
    CONSTRAINT fk_pushed_request_client FOREIGN KEY (client_id)
        REFERENCES client (id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- The reserved role of administrators.
INSERT INTO role (name, description)
VALUES ('admin', 'Administrator: manages accounts, roles, and clients in the back office.');
