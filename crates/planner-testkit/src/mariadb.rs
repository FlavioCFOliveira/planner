//! MariaDB 11.8 test container with the required server settings (testing.md T5,
//! `deploy/mariadb/planner.cnf`).

use testcontainers::core::wait::LogWaitStrategy;
use testcontainers::core::{ContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

/// Root password of the test container.
pub const ROOT_PASSWORD: &str = "planner-test-root";

/// Server options of `deploy/mariadb/planner.cnf`, passed as command arguments.
const SERVER_ARGS: [&str; 6] = [
    "--sql-mode=STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_AUTO_CREATE_USER,NO_ENGINE_SUBSTITUTION",
    "--max-allowed-packet=64M",
    "--innodb-snapshot-isolation=ON",
    "--max-connections=151",
    "--table-definition-cache=8000",
    "--table-open-cache=8000",
];

/// A running MariaDB 11.8 container. The container stops when this value is dropped.
pub struct TestMariaDb {
    container: ContainerAsync<GenericImage>,
    host: String,
    port: u16,
}

impl TestMariaDb {
    /// Host on which the container's port 3306 is published.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Host port mapped to the container's port 3306.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `mysql://` URL of the root account.
    #[must_use]
    pub fn root_url(&self) -> String {
        format!("mysql://root:{ROOT_PASSWORD}@{}:{}", self.host, self.port)
    }

    /// The underlying container.
    #[must_use]
    pub fn container(&self) -> &ContainerAsync<GenericImage> {
        &self.container
    }
}

/// Starts a MariaDB 11.8 container configured with the required server settings.
///
/// The entrypoint prints `ready for connections` once for its temporary initialisation server
/// and once for the final server, so readiness waits for the second occurrence.
///
/// # Panics
///
/// Panics when the container engine is unavailable or the container does not become ready:
/// test support fails the test loudly.
pub async fn start_mariadb() -> TestMariaDb {
    let container = GenericImage::new("mariadb", "11.8")
        .with_exposed_port(ContainerPort::Tcp(3306))
        .with_wait_for(WaitFor::log(
            LogWaitStrategy::stderr("ready for connections").with_times(2),
        ))
        .with_env_var("MARIADB_ROOT_PASSWORD", ROOT_PASSWORD)
        .with_cmd(SERVER_ARGS)
        .start()
        .await
        .expect("start the MariaDB 11.8 test container");
    let host = container
        .get_host()
        .await
        .expect("container host")
        .to_string();
    let port = container
        .get_host_port_ipv4(3306)
        .await
        .expect("container port 3306");
    TestMariaDb {
        container,
        host,
        port,
    }
}
