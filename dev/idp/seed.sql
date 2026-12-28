-- Test seed of the resoc identity provider: the planner OIDC client and the test accounts. Test
-- values only: every secret and password below is published here, so this file must never be
-- applied to a deployment, nor to the identity provider that a development environment uses.
--
-- Used only by the automatic tests: applied to the database `idp` (schema: dev/idp/schema.sql)
-- by the OIDC test fixture of planner-testkit. Re-runnable: rows are upserted, and the client's
-- URI lists are replaced; consents, sessions and grants of the accounts are kept.
--
-- Client "planner (dev)" (PLANNER_OIDC_CLIENT_ID / PLANNER_OIDC_CLIENT_SECRET):
--   client_id      f9d1c3c1-2755-4fa5-b372-6e6eb6407c00
--   client_secret  u0PU-4Q53g0Fr16bjTrGN8Q3lpmFmMgfkLjSCa89gyo
--   scopes         openid profile email; PKCE required; ES256 ID tokens
--   redirect URIs  https://localhost:8443/auth/callback, https://localhost/auth/callback
--   The stored value is the SHA-256 of the secret's 32 bytes (the secret is their unpadded
--   base64url), as the IdP stores every client secret.
--
-- Accounts: `id` is the OIDC `sub` (PLANNER_FIRST_ADMIN_SUB = admin1's). Each address is
-- verified, each name set, each password `<user>-dev-password` (the IdP accepts 15 to 128
-- characters), stored as an Argon2id PHC string with the IdP's parameters (m=19456, t=2, p=1,
-- 32-byte output), so no rehash happens at login:
--   admin1     0b9f6c1e-4d2a-4f3b-8a7e-1c5d9e2f3a41  admin1@planner.test     admin1-dev-password
--   ana        5a7c2e94-8b1d-4c6f-9e3a-2d4b6f8a0c12  ana@planner.test        ana-dev-password
--   bruno      9d3e5f71-2a6c-4b8d-8f1e-3c5a7b9d1e23  bruno@planner.test      bruno-dev-password
--   long-name  c4e6a8b0-1d3f-4a5c-9b7e-4d6f8a0c2e34  long-name@planner.test  long-name-dev-password
--   (long-name: a 70-code-point name, over the 64 planner keeps, FR-IDN-023)

INSERT INTO client (id, name, secret_hash, allowed_scopes, require_pkce,
                    id_token_signed_response_alg)
VALUES ('f9d1c3c1-2755-4fa5-b372-6e6eb6407c00', 'planner (dev)',
        UNHEX('83B41A05F17321A2AE7A2E33A3B586991A3D8DEA93B2C106E11C7F23F557F015'),
        'openid,profile,email', TRUE, 'ES256')
ON DUPLICATE KEY UPDATE
    name = VALUE(name),
    secret_hash = VALUE(secret_hash),
    allowed_scopes = VALUE(allowed_scopes),
    require_pkce = VALUE(require_pkce),
    id_token_signed_response_alg = VALUE(id_token_signed_response_alg);

DELETE FROM client_redirect_uri WHERE client_id = 'f9d1c3c1-2755-4fa5-b372-6e6eb6407c00';
INSERT INTO client_redirect_uri (client_id, uri, any_port) VALUES
    ('f9d1c3c1-2755-4fa5-b372-6e6eb6407c00', 'https://localhost:8443/auth/callback', FALSE),
    ('f9d1c3c1-2755-4fa5-b372-6e6eb6407c00', 'https://localhost/auth/callback', FALSE);

DELETE FROM client_post_logout_redirect_uri
WHERE client_id = 'f9d1c3c1-2755-4fa5-b372-6e6eb6407c00';
INSERT INTO client_post_logout_redirect_uri (client_id, uri) VALUES
    ('f9d1c3c1-2755-4fa5-b372-6e6eb6407c00', 'https://localhost:8443/'),
    ('f9d1c3c1-2755-4fa5-b372-6e6eb6407c00', 'https://localhost/');

INSERT INTO account (id, email, email_verified, name, password_hash, totp_secret,
                     totp_last_step, failed_logins, locked_until, backoffice_failed_logins,
                     backoffice_locked_until, disabled, access_revoked_at, created_at)
VALUES
    ('0b9f6c1e-4d2a-4f3b-8a7e-1c5d9e2f3a41', 'admin1@planner.test', TRUE, 'Admin One',
     '$argon2id$v=19$m=19456,t=2,p=1$AlzT1mA69qf5Po7ipl/AfA$S3zx+CUVe3BrTxQ3jqpicXFBlD6JjrgM7UpbOFKOyLI',
     NULL, NULL, 0, NULL, 0, NULL, FALSE, NULL, UTC_TIMESTAMP()),
    ('5a7c2e94-8b1d-4c6f-9e3a-2d4b6f8a0c12', 'ana@planner.test', TRUE, 'Ana Silva',
     '$argon2id$v=19$m=19456,t=2,p=1$bsm3aOy+4BRuL3WoMcKrJA$44LLcJfAfeCIYCMwgm7M7D3phIA2buUb2ZWIM4BAJO4',
     NULL, NULL, 0, NULL, 0, NULL, FALSE, NULL, UTC_TIMESTAMP()),
    ('9d3e5f71-2a6c-4b8d-8f1e-3c5a7b9d1e23', 'bruno@planner.test', TRUE, 'Bruno Costa',
     '$argon2id$v=19$m=19456,t=2,p=1$o7tS1+Hi4fywXHIWj1sm4g$HGP4wc8BMrMY8/sxoINKmRlblddLfUfWHqbg7XZi7Ww',
     NULL, NULL, 0, NULL, 0, NULL, FALSE, NULL, UTC_TIMESTAMP()),
    ('c4e6a8b0-1d3f-4a5c-9b7e-4d6f8a0c2e34', 'long-name@planner.test', TRUE,
     'Maximiliano Bartolomeu Constantino Fernandes de Albuquerque Sousa Lobo',
     '$argon2id$v=19$m=19456,t=2,p=1$xbyR1kQRy6VTrgqJGOffRA$fX9u25f2o/mPl6zZHM5pFwRazgZUWNfASyHS4vk+FkE',
     NULL, NULL, 0, NULL, 0, NULL, FALSE, NULL, UTC_TIMESTAMP())
ON DUPLICATE KEY UPDATE
    email = VALUE(email),
    email_verified = VALUE(email_verified),
    name = VALUE(name),
    password_hash = VALUE(password_hash),
    failed_logins = 0,
    locked_until = NULL,
    disabled = FALSE;
