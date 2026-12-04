//! Keycloak 26.8.2 test container, the reference Identity Provider of the OIDC tests
//! (testing.md › Integration tests, OIDC; security.md SE1 [S46]).
//!
//! The container runs `start-dev --import-realm` with the development realm
//! `dev/keycloak/planner-realm.json` copied into its import directory, as `dev/compose.yaml`
//! does, so the tests and the development environment share one realm: the client `planner`
//! (secret `dev-secret`, PKCE S256, redirect URI `https://localhost:8443/auth/callback`) and the
//! users of [`REALM_USERS`].
//!
//! Keycloak derives the issuer from the request's host, so every party (the server under test
//! and the test's own HTTP client) reaches the container through [`TestKeycloak::issuer`]. The
//! realm requires TLS only for external clients (`sslRequired: external`); a client on the
//! Docker host reaches the container from the bridge network, a private address, so plain
//! HTTP is accepted.

use std::collections::HashMap;
use std::time::Duration;

use testcontainers::bollard::errors::Error as DockerError;
use testcontainers::bollard::query_parameters::{
    ListContainersOptionsBuilder, RemoveContainerOptionsBuilder,
};
use testcontainers::core::client::docker_client_instance;
use testcontainers::core::{ContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::OnceCell;

use crate::mariadb::{CONTAINER_LABEL, PID_LABEL};

/// The development realm (`dev/keycloak/planner-realm.json`).
pub const REALM_JSON: &str = include_str!("../../../dev/keycloak/planner-realm.json");

/// The realm's name.
pub const REALM: &str = "planner";

/// The OIDC client of the realm (`PLANNER_OIDC_CLIENT_ID`).
pub const CLIENT_ID: &str = "planner";

/// The client's secret in the realm (`PLANNER_OIDC_CLIENT_SECRET`).
pub const CLIENT_SECRET: &str = "dev-secret";

/// The public origin whose `/auth/callback` the realm accepts as redirect URI
/// (`PLANNER_PUBLIC_URL` of a server under test that logs in through this container).
pub const PUBLIC_URL: &str = "https://localhost:8443";

/// Value of [`CONTAINER_LABEL`] on the Keycloak containers.
const CONTAINER_LABEL_VALUE: &str = "keycloak";

/// Where `start-dev --import-realm` reads realm files.
const IMPORT_PATH: &str = "/opt/keycloak/data/import/planner-realm.json";

/// One user of the realm: credentials and the `sub` Keycloak asserts (the user's fixed id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealmUser {
    /// Login name.
    pub username: &'static str,
    /// Password.
    pub password: &'static str,
    /// The ID Token `sub`.
    pub subject: &'static str,
    /// The `name` claim (given and family names), `None` when the realm gives none.
    pub name: Option<&'static str>,
    /// The `email` claim, `None` when the realm gives none.
    pub email: Option<&'static str>,
}

/// `admin1`: the subject of `PLANNER_FIRST_ADMIN_SUB` in the development environment.
pub const ADMIN1: RealmUser = RealmUser {
    username: "admin1",
    password: "admin1-pass",
    subject: "0b9f6c1e-4d2a-4f3b-8a7e-1c5d9e2f3a41",
    name: Some("Admin One"),
    email: Some("admin1@planner.test"),
};

/// `ana`.
pub const ANA: RealmUser = RealmUser {
    username: "ana",
    password: "ana-pass",
    subject: "5a7c2e94-8b1d-4c6f-9e3a-2d4b6f8a0c12",
    name: Some("Ana Silva"),
    email: Some("ana@planner.test"),
};

/// `bruno`.
pub const BRUNO: RealmUser = RealmUser {
    username: "bruno",
    password: "bruno-pass",
    subject: "9d3e5f71-2a6c-4b8d-8f1e-3c5a7b9d1e23",
    name: Some("Bruno Costa"),
    email: Some("bruno@planner.test"),
};

/// `long-name`: a 70-code-point first name, no last name and no e-mail (FR-IDN-023).
pub const LONG_NAME: RealmUser = RealmUser {
    username: "long-name",
    password: "long-name-pass",
    subject: "c4e6a8b0-1d3f-4a5c-9b7e-4d6f8a0c2e34",
    name: Some("Maximiliano Bartolomeu Constantino Fernandes de Albuquerque Sousa Lobo"),
    email: None,
};

/// Every user of the realm.
pub const REALM_USERS: [RealmUser; 4] = [ADMIN1, ANA, BRUNO, LONG_NAME];

static SHARED: OnceCell<TestKeycloak> = OnceCell::const_new();

/// A running Keycloak 26.8.2 container with the development realm. The container stops when
/// this value is dropped.
pub struct TestKeycloak {
    container: ContainerAsync<GenericImage>,
    host: String,
    port: u16,
}

impl TestKeycloak {
    /// The container shared by every test of one test binary, started by the first call
    /// ([`start_keycloak`]). Logins of different tests do not interfere: each login starts
    /// from a browser without Keycloak cookies, and the realm keeps no state the tests read.
    ///
    /// The container is not removed when the binary exits (a static is never dropped): the
    /// next [`start_keycloak`] of any test process removes it.
    pub async fn shared() -> &'static Self {
        SHARED.get_or_init(start_keycloak).await
    }

    /// Host on which the container's port 8080 is published.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Host port mapped to the container's port 8080.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `http://<host>:<port>`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    /// The realm's issuer, `http://<host>:<port>/realms/planner` (`PLANNER_OIDC_ISSUER`), as
    /// Keycloak names it in its discovery document when reached at that address.
    #[must_use]
    pub fn issuer(&self) -> String {
        format!("{}/realms/{REALM}", self.base_url())
    }

    /// The realm's authorization endpoint (`PLANNER_OIDC_AUTH_ENDPOINT`).
    #[must_use]
    pub fn authorization_endpoint(&self) -> String {
        format!("{}/protocol/openid-connect/auth", self.issuer())
    }

    /// The realm's token endpoint (`PLANNER_OIDC_TOKEN_ENDPOINT`).
    #[must_use]
    pub fn token_endpoint(&self) -> String {
        format!("{}/protocol/openid-connect/token", self.issuer())
    }

    /// The realm's JWKS URI (`PLANNER_OIDC_JWKS_URI`).
    #[must_use]
    pub fn jwks_uri(&self) -> String {
        format!("{}/protocol/openid-connect/certs", self.issuer())
    }

    /// The realm's `UserInfo` endpoint (`PLANNER_OIDC_USERINFO_ENDPOINT`).
    #[must_use]
    pub fn userinfo_endpoint(&self) -> String {
        format!("{}/protocol/openid-connect/userinfo", self.issuer())
    }

    /// The underlying container.
    #[must_use]
    pub fn container(&self) -> &ContainerAsync<GenericImage> {
        &self.container
    }
}

/// Starts a Keycloak 26.8.2 container with the development realm imported.
///
/// First removes the leftover Keycloak containers of earlier test processes (labelled
/// [`CONTAINER_LABEL`]`=keycloak`, with a [`PID_LABEL`] naming a process that no longer exists
/// or no such label), as [`crate::start_mariadb`] does for MariaDB. Readiness waits for
/// Keycloak's `Listening on:` line, printed after the realm import has finished.
///
/// # Panics
///
/// Panics when the container engine is unavailable, a leftover container cannot be removed, or
/// the container does not become ready within 5 minutes: test support fails the test loudly.
pub async fn start_keycloak() -> TestKeycloak {
    remove_stale_containers().await;
    let container = GenericImage::new("quay.io/keycloak/keycloak", "26.8.2")
        .with_exposed_port(ContainerPort::Tcp(8080))
        .with_wait_for(WaitFor::message_on_either_std("Listening on:"))
        .with_env_var("KC_BOOTSTRAP_ADMIN_USERNAME", "admin")
        .with_env_var("KC_BOOTSTRAP_ADMIN_PASSWORD", "admin")
        .with_copy_to(IMPORT_PATH, REALM_JSON.as_bytes().to_vec())
        .with_label(CONTAINER_LABEL, CONTAINER_LABEL_VALUE)
        .with_label(PID_LABEL, std::process::id().to_string())
        .with_cmd(["start-dev", "--import-realm"])
        // A cold JVM start with the realm import takes about half a minute on the baseline
        // Raspberry Pi; the default 60 s leaves no margin under a parallel build.
        .with_startup_timeout(Duration::from_secs(300))
        .start()
        .await
        .expect("start the Keycloak 26.8.2 test container");
    let host = container
        .get_host()
        .await
        .expect("container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(8080)
        .await
        .expect("container port 8080");
    TestKeycloak {
        container,
        host,
        port,
    }
}

/// Removes the containers labelled [`CONTAINER_LABEL`]`=keycloak` whose owning test process no
/// longer exists.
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
        .expect("list the planner-testkit Keycloak containers");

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
            Err(e) => panic!("remove the stale Keycloak container {id}: {e}"),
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
    use super::{REALM_JSON, REALM_USERS, is_stale};

    #[test]
    fn stale_owner_detection() {
        assert!(is_stale(None));
        assert!(is_stale(Some("not-a-pid")));
        assert!(!is_stale(Some(&std::process::id().to_string())));
    }

    /// The constants of this module name the realm file's users, client and redirect URI.
    #[test]
    fn constants_match_the_realm_file() {
        assert!(REALM_JSON.contains("\"realm\": \"planner\""));
        assert!(REALM_JSON.contains("\"clientId\": \"planner\""));
        assert!(REALM_JSON.contains("\"secret\": \"dev-secret\""));
        assert!(REALM_JSON.contains("\"https://localhost:8443/auth/callback\""));
        for user in REALM_USERS {
            assert!(
                REALM_JSON.contains(&format!("\"id\": \"{}\"", user.subject)),
                "{}",
                user.username
            );
            assert!(
                REALM_JSON.contains(&format!("\"username\": \"{}\"", user.username)),
                "{}",
                user.username
            );
            assert!(
                REALM_JSON.contains(&format!("\"value\": \"{}\"", user.password)),
                "{}",
                user.username
            );
            if let Some(email) = user.email {
                assert!(REALM_JSON.contains(email), "{}", user.username);
            }
        }
        // FR-IDN-023: the long name is 70 code points, over the 64 kept.
        let long = super::LONG_NAME.name.expect("a name");
        assert_eq!(long.chars().count(), 70);
        assert!(REALM_JSON.contains(long));
    }
}
