//! Environment handling shared by the development examples of `planner-data-mariadb`
//! (`setup_central_schema`, `setup_reference_project`). Not an example itself: Cargo builds an
//! example only from a file at the root of `examples/` or from a `main.rs` in a subdirectory.

use std::env;
use std::error::Error;

use planner_data_mariadb::config::{DEFAULT_PORT, DbAccount, MariaDbConfig};

/// The configuration of the examples, from the environment:
///
/// * `DATABASE_URL`: `mysql://<user>:<password>@<host>[:<port>]/<database>`, the account opened
///   as both the migration and the provisioning account, for example root;
/// * `PLANNER_DB_RUNTIME_USER`, `PLANNER_DB_RUNTIME_HOST`: the runtime account named by the
///   GRANT and REVOKE steps (database-schema.md Privileges). It is never opened, so its password
///   is not read.
///
/// # Errors
///
/// A message naming the missing variable, or the malformed `DATABASE_URL`.
pub fn config_from_env() -> Result<MariaDbConfig, Box<dyn Error>> {
    let url = required("DATABASE_URL")?;
    let runtime_user = required("PLANNER_DB_RUNTIME_USER")?;
    let runtime_host = required("PLANNER_DB_RUNTIME_HOST")?;
    let target = DatabaseUrl::parse(&url)?;

    let account = DbAccount {
        user: target.user,
        password: target.password,
    };
    let runtime = DbAccount {
        user: runtime_user,
        password: String::new(),
    };
    let mut config =
        MariaDbConfig::new(target.host, runtime, runtime_host, account.clone(), account);
    config.port = target.port;
    Ok(config)
}

/// The value of the environment variable `name`.
fn required(name: &str) -> Result<String, Box<dyn Error>> {
    env::var(name).map_err(|_| format!("{name} is required").into())
}

/// The parts of `DATABASE_URL` the connections need.
struct DatabaseUrl {
    host: String,
    port: u16,
    user: String,
    password: String,
}

impl DatabaseUrl {
    /// Parses `mysql://<user>[:<password>]@<host>[:<port>][/<database>][?<options>]` (also
    /// `mariadb://`); the user and password are percent-decoded, the database and options are
    /// ignored (every catalogue statement names its database, DA2).
    fn parse(url: &str) -> Result<Self, Box<dyn Error>> {
        let invalid =
            || "DATABASE_URL is not mysql://user:password@host[:port]/database".to_owned();
        let rest = url
            .strip_prefix("mysql://")
            .or_else(|| url.strip_prefix("mariadb://"))
            .ok_or_else(invalid)?;
        let authority = rest.split(['/', '?']).next().unwrap_or_default();
        let (userinfo, hostport) = authority.rsplit_once('@').ok_or_else(invalid)?;
        let (user, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
        let (host, port) = match hostport.strip_prefix('[') {
            Some(bracketed) => {
                let (host, after) = bracketed.split_once(']').ok_or_else(invalid)?;
                (host, after.strip_prefix(':'))
            }
            None => match hostport.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (hostport, None),
            },
        };
        if host.is_empty() || user.is_empty() {
            return Err(invalid().into());
        }
        let port = match port {
            Some(port) => port.parse().map_err(|_| invalid())?,
            None => DEFAULT_PORT,
        };
        Ok(Self {
            host: host.to_owned(),
            port,
            user: percent_decode(user).ok_or_else(invalid)?,
            password: percent_decode(password).ok_or_else(invalid)?,
        })
    }
}

/// `text` with every `%XX` replaced by its byte; `None` when an escape is malformed or the
/// result is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'%' {
            let [high, low, ..] = tail else {
                return None;
            };
            let digit = |byte: u8| char::from(byte).to_digit(16);
            let value = digit(*high)? * 16 + digit(*low)?;
            bytes.push(u8::try_from(value).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}
