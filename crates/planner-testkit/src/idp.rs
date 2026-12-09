//! The resoc identity provider 0.2.0 in test containers, the reference Identity Provider of the
//! OIDC tests (testing.md › Integration tests, OIDC; security.md SE1 [S46]).
//!
//! Two containers: MariaDB 12.3 with the database `idp`, loaded on its first start with the
//! `IdP`'s schema and the development seed of `dev/idp/` (the planner client and the accounts of
//! [`ACCOUNTS`], shared with `dev/compose.yaml`) plus the test-only clients of
//! [`EXPLICIT_CLIENT_ID`] and [`EXPLICIT_RS256_CLIENT_ID`]; and the `IdP`'s FRONTEND (`registry.flavio.dev/resoc-idp-frontend`),
//! the OIDC provider, with signing keys generated for the run.
//!
//! FRONTEND runs with `IDP_TLS=off`, which the `IdP` accepts only on a loopback listener, so it
//! shares the host's network namespace and listens on `127.0.0.1:<port>`: the issuer is
//! `http://127.0.0.1:<port>`, which the server under test and the test's own HTTP client both
//! reach. Plain HTTP keeps the server under test on its normal trust store (a private CA would
//! need `SSL_CERT_FILE`, process-wide); the development environment runs the same `IdP` over
//! HTTPS (`dev/compose.yaml`).

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use testcontainers::bollard::errors::Error as DockerError;
use testcontainers::bollard::query_parameters::{
    ListContainersOptionsBuilder, RemoveContainerOptionsBuilder,
};
use testcontainers::core::client::docker_client_instance;
use testcontainers::core::wait::LogWaitStrategy;
use testcontainers::core::{ContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, CopyTargetOptions, GenericImage, ImageExt};
use tokio::sync::OnceCell;

use crate::mariadb::{CONTAINER_LABEL, PID_LABEL};

/// The `IdP`'s schema (`dev/idp/schema.sql`, its release's `db/schema.sql`).
pub const SCHEMA_SQL: &str = include_str!("../../../dev/idp/schema.sql");

/// The development seed (`dev/idp/seed.sql`): the planner client and the accounts.
pub const SEED_SQL: &str = include_str!("../../../dev/idp/seed.sql");

/// The image tag of FRONTEND, the same as `dev/compose.yaml`'s.
pub const IMAGE_TAG: &str = "0.2.0";

/// The planner client of the seed (`PLANNER_OIDC_CLIENT_ID`): ES256 ID tokens, the `IdP`'s
/// default, read through discovery.
pub const CLIENT_ID: &str = "f9d1c3c1-2755-4fa5-b372-6e6eb6407c00";

/// The secret of [`CLIENT_ID`] (`PLANNER_OIDC_CLIENT_SECRET`).
pub const CLIENT_SECRET: &str = "u0PU-4Q53g0Fr16bjTrGN8Q3lpmFmMgfkLjSCa89gyo";

/// A test-only client for the explicit-endpoints mode (no discovery): the same scopes, PKCE
/// and redirect URIs as [`CLIENT_ID`], with ES256 ID tokens (`id_token_signed_response_alg`),
/// the `IdP`'s default. Without metadata, the server accepts every asymmetric algorithm of
/// FR-IDN-024, verified with the configured JWKS.
pub const EXPLICIT_CLIENT_ID: &str = "61b88a42-c8bf-466e-b706-482cc80de00c";

/// The secret of [`EXPLICIT_CLIENT_ID`].
pub const EXPLICIT_CLIENT_SECRET: &str = "AboEWaYMcAtyHtjeLQ-4eVesXLjQsyhvqcZEZoQRDMs";

/// A second test-only client for the explicit-endpoints mode, identical to
/// [`EXPLICIT_CLIENT_ID`] but with RS256 ID tokens: an ID token algorithm other than the
/// `IdP`'s default under FR-IDN-024. Its secret is [`EXPLICIT_CLIENT_SECRET`].
pub const EXPLICIT_RS256_CLIENT_ID: &str = "45e0aa4b-0e36-4aef-bee3-39d3a3909d66";

/// The rows of [`EXPLICIT_CLIENT_ID`] and [`EXPLICIT_RS256_CLIENT_ID`], applied after
/// [`SEED_SQL`]; the stored value is the SHA-256 of the secret's 32 bytes, as the `IdP` stores
/// every client secret.
pub const EXPLICIT_CLIENT_SQL: &str = "\
INSERT INTO client (id, name, secret_hash, allowed_scopes, require_pkce, id_token_signed_response_alg)
VALUES ('61b88a42-c8bf-466e-b706-482cc80de00c', 'planner (tests, explicit endpoints)',
        UNHEX('A14A0249257DBECB2E73D2CD3FCC0A22692CD82D5587B0C657BE5E741171458E'),
        'openid,profile,email', TRUE, 'ES256'),
       ('45e0aa4b-0e36-4aef-bee3-39d3a3909d66', 'planner (tests, explicit endpoints, RS256)',
        UNHEX('A14A0249257DBECB2E73D2CD3FCC0A22692CD82D5587B0C657BE5E741171458E'),
        'openid,profile,email', TRUE, 'RS256');
INSERT INTO client_redirect_uri (client_id, uri, any_port) VALUES
    ('61b88a42-c8bf-466e-b706-482cc80de00c', 'https://localhost:8443/auth/callback', FALSE),
    ('45e0aa4b-0e36-4aef-bee3-39d3a3909d66', 'https://localhost:8443/auth/callback', FALSE);
";

/// The public origin whose `/auth/callback` both clients accept as redirect URI
/// (`PLANNER_PUBLIC_URL` of a server under test that logs in through this `IdP`).
pub const PUBLIC_URL: &str = "https://localhost:8443";

/// Value of [`CONTAINER_LABEL`] on the `IdP`'s containers (FRONTEND and its MariaDB).
const CONTAINER_LABEL_VALUE: &str = "resoc-idp";

/// The database account of FRONTEND (the `IdP`'s development account, `MARIADB_USER`).
const DB_USER: &str = "idp";

/// Its password.
const DB_PASSWORD: &str = "idp";

/// `IDP_TOTP_KEY_FILE`: base64 of the 32 bytes `test-only-totp-key-of-planner-32`. No test
/// enables two-step sign-in, so the key encrypts nothing; FRONTEND requires the file.
const TOTP_KEY: &str = "dGVzdC1vbmx5LXRvdHAta2V5LW9mLXBsYW5uZXItMzI=\n";

/// One account of the seed: credentials and the claims the `IdP` asserts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdpAccount {
    /// Short name, for messages.
    pub username: &'static str,
    /// Password (the `IdP` accepts 15 to 128 characters).
    pub password: &'static str,
    /// The ID Token `sub` (the account's fixed id).
    pub subject: &'static str,
    /// The `name` claim, `None` when the account has none.
    pub name: Option<&'static str>,
    /// The `email` claim, verified, also the sign-in name: the `IdP` requires one per account.
    pub email: &'static str,
}

/// `admin1`: the subject of `PLANNER_FIRST_ADMIN_SUB` in the development environment.
pub const ADMIN1: IdpAccount = IdpAccount {
    username: "admin1",
    password: "admin1-dev-password",
    subject: "0b9f6c1e-4d2a-4f3b-8a7e-1c5d9e2f3a41",
    name: Some("Admin One"),
    email: "admin1@planner.test",
};

/// `ana`.
pub const ANA: IdpAccount = IdpAccount {
    username: "ana",
    password: "ana-dev-password",
    subject: "5a7c2e94-8b1d-4c6f-9e3a-2d4b6f8a0c12",
    name: Some("Ana Silva"),
    email: "ana@planner.test",
};

/// `bruno`.
pub const BRUNO: IdpAccount = IdpAccount {
    username: "bruno",
    password: "bruno-dev-password",
    subject: "9d3e5f71-2a6c-4b8d-8f1e-3c5a7b9d1e23",
    name: Some("Bruno Costa"),
    email: "bruno@planner.test",
};

/// `long-name`: a 70-code-point name, over the 64 kept (FR-IDN-023).
pub const LONG_NAME: IdpAccount = IdpAccount {
    username: "long-name",
    password: "long-name-dev-password",
    subject: "c4e6a8b0-1d3f-4a5c-9b7e-4d6f8a0c2e34",
    name: Some("Maximiliano Bartolomeu Constantino Fernandes de Albuquerque Sousa Lobo"),
    email: "long-name@planner.test",
};

/// Every account of the seed.
pub const ACCOUNTS: [IdpAccount; 4] = [ADMIN1, ANA, BRUNO, LONG_NAME];

static SHARED: OnceCell<TestIdp> = OnceCell::const_new();

/// A running `IdP`: FRONTEND and its MariaDB. The containers stop when this value is dropped.
pub struct TestIdp {
    frontend: ContainerAsync<GenericImage>,
    database: ContainerAsync<GenericImage>,
    port: u16,
}

impl TestIdp {
    /// The `IdP` shared by every test of one test binary, started by the first call
    /// ([`start_idp`]). Logins of different tests do not interfere: each login starts from a
    /// browser without `IdP` cookies, and the only state the `IdP` keeps between logins is the
    /// consent an account gives the client, which skips the consent page of later logins.
    ///
    /// The containers are not removed when the binary exits (a static is never dropped): the
    /// next [`start_idp`] of any test process removes them.
    pub async fn shared() -> &'static Self {
        SHARED.get_or_init(start_idp).await
    }

    /// The port FRONTEND listens on, on the host's loopback address.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The issuer, `http://127.0.0.1:<port>` (`PLANNER_OIDC_ISSUER`, `IDP_PUBLIC_URL`).
    #[must_use]
    pub fn issuer(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The authorization endpoint (`PLANNER_OIDC_AUTH_ENDPOINT`).
    #[must_use]
    pub fn authorization_endpoint(&self) -> String {
        format!("{}/authorize", self.issuer())
    }

    /// The token endpoint (`PLANNER_OIDC_TOKEN_ENDPOINT`).
    #[must_use]
    pub fn token_endpoint(&self) -> String {
        format!("{}/token", self.issuer())
    }

    /// The JWKS URI (`PLANNER_OIDC_JWKS_URI`).
    #[must_use]
    pub fn jwks_uri(&self) -> String {
        format!("{}/jwks", self.issuer())
    }

    /// The `UserInfo` endpoint (`PLANNER_OIDC_USERINFO_ENDPOINT`).
    #[must_use]
    pub fn userinfo_endpoint(&self) -> String {
        format!("{}/userinfo", self.issuer())
    }

    /// FRONTEND's container.
    #[must_use]
    pub fn frontend(&self) -> &ContainerAsync<GenericImage> {
        &self.frontend
    }

    /// The MariaDB container.
    #[must_use]
    pub fn database(&self) -> &ContainerAsync<GenericImage> {
        &self.database
    }
}

/// Starts the `IdP`: MariaDB 12.3 with the schema, the seed and [`EXPLICIT_CLIENT_SQL`], then
/// FRONTEND on a free loopback port with freshly generated ES256 and RS256 signing keys.
///
/// First removes the leftover `IdP` containers of earlier test processes (labelled
/// [`CONTAINER_LABEL`]`=resoc-idp`, with a [`PID_LABEL`] naming a process that no longer exists
/// or no such label), as [`crate::start_mariadb`] does for its container. Readiness: MariaDB's
/// second `ready for connections` (after the initialisation scripts), then FRONTEND's
/// `listening` line, logged once its database, keys and listener are up.
///
/// # Panics
///
/// Panics when the container engine is unavailable, a leftover container cannot be removed, a
/// key cannot be generated, or a container does not become ready within 5 minutes: test
/// support fails the test loudly.
pub async fn start_idp() -> TestIdp {
    remove_stale_containers().await;
    let pid = std::process::id().to_string();

    let database = GenericImage::new("mariadb", "12.3")
        .with_exposed_port(ContainerPort::Tcp(3306))
        .with_wait_for(WaitFor::log(
            LogWaitStrategy::stderr("ready for connections").with_times(2),
        ))
        .with_env_var("MARIADB_ROOT_PASSWORD", "idp-test-root")
        .with_env_var("MARIADB_DATABASE", "idp")
        .with_env_var("MARIADB_USER", DB_USER)
        .with_env_var("MARIADB_PASSWORD", DB_PASSWORD)
        // The IdP's start-up check refuses text columns of another collation.
        .with_cmd([
            "--character-set-server=utf8mb4",
            "--collation-server=utf8mb4_uca1400_ai_ci",
        ])
        .with_copy_to(
            "/docker-entrypoint-initdb.d/10-schema.sql",
            SCHEMA_SQL.as_bytes().to_vec(),
        )
        .with_copy_to(
            "/docker-entrypoint-initdb.d/20-seed.sql",
            SEED_SQL.as_bytes().to_vec(),
        )
        .with_copy_to(
            "/docker-entrypoint-initdb.d/30-explicit-client.sql",
            EXPLICIT_CLIENT_SQL.as_bytes().to_vec(),
        )
        .with_label(CONTAINER_LABEL, CONTAINER_LABEL_VALUE)
        .with_label(PID_LABEL, pid.clone())
        .with_startup_timeout(Duration::from_secs(300))
        .start()
        .await
        .expect("start the IdP's MariaDB 12.3 test container");
    let db_port = database
        .get_host_port_ipv4(3306)
        .await
        .expect("MariaDB container port 3306");

    let port = free_loopback_port();
    let listen = format!("127.0.0.1:{port}");
    let issuer = format!("http://{listen}");
    let es256 = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .expect("generate the ES256 signing key")
        .serialize_pem();
    let rs256 = rcgen::KeyPair::generate_rsa_for(&rcgen::PKCS_RSA_SHA256, rcgen::RsaKeySize::_2048)
        .expect("generate the RS256 signing key")
        .serialize_pem();
    // The key files are copied in as root's, mode 0400 (the IdP refuses any group or other
    // permission), so FRONTEND runs as root to read them; the image's user 65532 could not.
    let key = |path: &str| CopyTargetOptions::new(path).with_mode(0o400);
    let frontend = GenericImage::new("registry.flavio.dev/resoc-idp-frontend", IMAGE_TAG)
        .with_wait_for(WaitFor::message_on_either_std("idp_web::server: listening"))
        .with_network("host")
        .with_user("0:0")
        .with_copy_to(key("/keys/jwt.pem"), es256.into_bytes())
        .with_copy_to(key("/keys/jwt-rsa.pem"), rs256.into_bytes())
        .with_copy_to(key("/keys/totp.key"), TOTP_KEY.as_bytes().to_vec())
        .with_env_var("IDP_TLS", "off")
        .with_env_var("IDP_LISTEN", listen)
        .with_env_var("IDP_PUBLIC_URL", issuer)
        .with_env_var("IDP_DB_HOST", "127.0.0.1")
        .with_env_var("IDP_DB_PORT", db_port.to_string())
        .with_env_var("IDP_DB_USER", DB_USER)
        .with_env_var("IDP_DB_PASSWORD", DB_PASSWORD)
        .with_env_var("IDP_DB_TLS", "insecure-plaintext")
        .with_env_var("IDP_JWT_KEY_FILE", "/keys/jwt.pem")
        .with_env_var("IDP_JWT_RSA_KEY_FILE", "/keys/jwt-rsa.pem")
        .with_env_var("IDP_TOTP_KEY_FILE", "/keys/totp.key")
        .with_env_var("IDP_BREACHED_PASSWORD_CHECK", "off")
        // Every login of a test binary comes from 127.0.0.1: the default 10 a minute would
        // answer 429 to the later ones (10000 is the IdP's maximum).
        .with_env_var("IDP_LOGIN_ATTEMPTS_PER_MINUTE", "10000")
        .with_label(CONTAINER_LABEL, CONTAINER_LABEL_VALUE)
        .with_label(PID_LABEL, pid)
        .with_startup_timeout(Duration::from_secs(300))
        .start()
        .await
        .expect("start the IdP FRONTEND test container");
    TestIdp {
        frontend,
        database,
        port,
    }
}

/// A port of the host's loopback address that no listener holds: bound, read, released.
/// FRONTEND binds it next; another process taking it meanwhile makes the start fail loudly.
fn free_loopback_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .expect("a free loopback port")
        .port()
}

/// Removes the containers labelled [`CONTAINER_LABEL`]`=resoc-idp` whose owning test process
/// no longer exists.
///
/// # Panics
///
/// Panics when the containers cannot be listed or a removal fails for a reason other than the
/// container being already gone or being removed.
async fn remove_stale_containers() {
    let docker = docker_client_instance()
        .await
        .expect("connect to the container engine");
    let filters = HashMap::from([(
        "label",
        vec![format!("{CONTAINER_LABEL}={CONTAINER_LABEL_VALUE}")],
    )]);
    let options = ListContainersOptionsBuilder::new()
        .all(true)
        .filters(&filters)
        .build();
    let containers = docker
        .list_containers(Some(options))
        .await
        .expect("list the planner-testkit IdP containers");

    for container in containers {
        let Some(id) = container.id else { continue };
        let owner = container
            .labels
            .as_ref()
            .and_then(|labels| labels.get(PID_LABEL))
            .map(String::as_str);
        if !is_stale(owner) {
            continue;
        }
        let options = RemoveContainerOptionsBuilder::new()
            .force(true)
            .v(true)
            .build();
        match docker.remove_container(&id, Some(options)).await {
            // 404: already removed; 409: removal already in progress.
            Ok(())
            | Err(DockerError::DockerResponseServerError {
                status_code: 404 | 409,
                ..
            }) => {}
            Err(e) => panic!("remove the stale IdP container {id}: {e}"),
        }
    }
}

/// Whether a container whose [`PID_LABEL`] is `owner` is a leftover: no label, a value that is
/// not a process id, or a process that no longer exists. This process is never stale.
fn is_stale(owner: Option<&str>) -> bool {
    match owner.map(str::parse::<u32>) {
        Some(Ok(pid)) => pid != std::process::id() && !process_exists(pid),
        None | Some(Err(_)) => true,
    }
}

/// Whether a process with id `pid` exists on this host.
#[cfg(target_os = "linux")]
fn process_exists(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// Whether a process with id `pid` exists on this host (`ps -p` succeeds for any user's process).
#[cfg(all(unix, not(target_os = "linux")))]
fn process_exists(pid: u32) -> bool {
    std::process::Command::new("ps")
        .args(["-p", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Without a portable check, every owner is taken to exist: nothing is removed.
#[cfg(not(unix))]
fn process_exists(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::{
        ACCOUNTS, CLIENT_ID, EXPLICIT_CLIENT_ID, EXPLICIT_CLIENT_SQL, EXPLICIT_RS256_CLIENT_ID,
        PUBLIC_URL, SEED_SQL, is_stale,
    };

    #[test]
    fn stale_owner_detection() {
        assert!(is_stale(None));
        assert!(is_stale(Some("not-a-pid")));
        assert!(!is_stale(Some(&std::process::id().to_string())));
    }

    /// The constants of this module name the seed's client, redirect URI and accounts.
    #[test]
    fn constants_match_the_seed_file() {
        assert!(SEED_SQL.contains(&format!("VALUES ('{CLIENT_ID}', 'planner (dev)'")));
        assert!(SEED_SQL.contains(&format!("'{PUBLIC_URL}/auth/callback'")));
        assert!(SEED_SQL.contains("'openid,profile,email', TRUE, 'ES256'"));
        assert!(EXPLICIT_CLIENT_SQL.contains(&format!("VALUES ('{EXPLICIT_CLIENT_ID}'")));
        assert!(EXPLICIT_CLIENT_SQL.contains(&format!("('{EXPLICIT_RS256_CLIENT_ID}'")));
        assert!(EXPLICIT_CLIENT_SQL.contains(&format!(
            "('{EXPLICIT_CLIENT_ID}', '{PUBLIC_URL}/auth/callback'"
        )));
        assert!(EXPLICIT_CLIENT_SQL.contains(&format!(
            "('{EXPLICIT_RS256_CLIENT_ID}', '{PUBLIC_URL}/auth/callback'"
        )));
        assert!(EXPLICIT_CLIENT_SQL.contains("'openid,profile,email', TRUE, 'ES256'),"));
        assert!(EXPLICIT_CLIENT_SQL.contains("'openid,profile,email', TRUE, 'RS256');"));
        for account in ACCOUNTS {
            let name = account.name.expect("every seeded account has a name");
            let row = format!("('{}', '{}', TRUE,", account.subject, account.email);
            let at = SEED_SQL
                .find(&row)
                .unwrap_or_else(|| panic!("{}: {row}", account.username));
            assert!(
                SEED_SQL[at..].contains(&format!("'{name}'")),
                "{}",
                account.username
            );
            // The documented password, within the IdP's 15 to 128 characters.
            assert!(
                SEED_SQL.lines().any(|line| line.starts_with("--")
                    && line.contains(account.subject)
                    && line.split_whitespace().any(|word| word == account.email)
                    && line.split_whitespace().any(|word| word == account.password)),
                "{}",
                account.username
            );
            assert!((15..=128).contains(&account.password.chars().count()));
        }
        // FR-IDN-023: the long name is 70 code points, over the 64 kept.
        let long = super::LONG_NAME.name.expect("a name");
        assert_eq!(long.chars().count(), 70);
    }
}
