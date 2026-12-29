//! A seeded, long-running server for the AI-agent validation run of the CLI (rmp #144;
//! NFR-USE-001, NFR-USE-002): an AI agent drives the CLI from `planner schema` only, against
//! this server, and the run is recorded in `docs/benchmarks/cli-agent-run.md`.
//!
//! Not a test: an environment started by hand, ignored by every normal run, inside the module
//! `e2e` (skipped by the filter `--skip e2e::`; Linux and macOS):
//!
//! ```text
//! PLANNER_E2E_SERVER_BIN=$PWD/target/debug/planner-server \
//! PLANNER_AGENT_ENV_DIR=/path/to/env \
//!   cargo test -p planner-cli --test e2e_agent_env -- --ignored --nocapture
//! ```
//!
//! It starts the real server over a fresh `planner-testkit` database set (the e2e harness),
//! seeds the project, then writes into `PLANNER_AGENT_ENV_DIR`:
//!
//! * `bin/planner`: a copy of the CLI under test, so a rebuild does not change it mid-run;
//! * `home/`, `xdg/`: the CLI's isolated home and configuration (its DEVICE-ID and server);
//! * `ca.pem`: the CA of the server's TLS front, generated at run time (the e2e harness);
//! * `env.sh`: exports `HOME`, `XDG_CONFIG_HOME`, `PLANNER_SERVER_URL` (the front's `https`
//!   origin), `SSL_CERT_FILE` (`ca.pem`, the CLI's trust store), and the owner's setup
//!   token as `PLANNER_TOKEN` with its DEVICE-ID as `PLANNER_DEVICE_ID` (cli.md, Overrides;
//!   FR-AUTH-061), and prepends `bin/` to `PATH`;
//! * `schema.json`: the output of `planner schema`;
//! * `seed.json`: the ids of the seeded rows and the process ids, for the coordinator only;
//! * `ready`: written last, once everything above exists.
//!
//! The server then runs until a file `stop` appears in the directory; the test removes it,
//! copies the server's log to `server-last.log`, stops the server and exits. Killing the test process instead leaves the server running:
//! kill the `server_pid` of `seed.json` as well.
//!
//! It holds the MariaDB that every test shares (testing.md T5) while it runs: other tests with a database
//! wait until it stops. After a kill, the next one takes the database away from the server left running.

mod support;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod e2e {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::support::one_json;
    use crate::support::server::{PROJECT, TestServer};

    /// The variable naming the environment directory.
    const ENV_DIR: &str = "PLANNER_AGENT_ENV_DIR";

    /// The CLI of the environment: the copied binary with the isolated home and configuration
    /// and no other variable.
    struct Cli {
        bin: PathBuf,
        home: PathBuf,
        xdg: PathBuf,
        /// The server's CA (PEM), the CLI's trust store through `SSL_CERT_FILE`.
        ca: PathBuf,
        /// `PLANNER_TOKEN` and `PLANNER_DEVICE_ID`, once the setup token exists.
        setup: Option<(String, String)>,
    }

    impl Cli {
        /// Runs `planner <args>` with `stdin`; asserts success and returns the JSON value.
        #[track_caller]
        fn ok_with(&self, args: &[&str], stdin: Option<&str>) -> Value {
            let mut command = Command::new(&self.bin);
            command
                .env_clear()
                .env("HOME", &self.home)
                .env("XDG_CONFIG_HOME", &self.xdg)
                .env("SSL_CERT_FILE", &self.ca);
            if let Some((token, device)) = &self.setup {
                command
                    .env("PLANNER_TOKEN", token)
                    .env("PLANNER_DEVICE_ID", device);
            }
            let mut child = command
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn planner");
            {
                use std::io::Write as _;
                let mut input = child.stdin.take().expect("stdin piped");
                input
                    .write_all(stdin.unwrap_or("").as_bytes())
                    .expect("write stdin");
            }
            let output = child.wait_with_output().expect("run planner");
            let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
            let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
            assert!(
                output.status.success() && stderr.is_empty(),
                "planner {args:?} failed ({}): {stderr}",
                output.status
            );
            one_json(&stdout).unwrap_or_else(|e| panic!("stdout of {args:?}: {e}"))
        }

        #[track_caller]
        fn ok(&self, args: &[&str]) -> Value {
            self.ok_with(args, None)
        }

        /// A project-scoped command (`--project` appended).
        #[track_caller]
        fn ok_p(&self, args: &[&str]) -> Value {
            let mut full = args.to_vec();
            full.extend(["--project", PROJECT]);
            self.ok(&full)
        }
    }

    fn id(value: &Value) -> String {
        value["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("no id in {value}"))
            .to_string()
    }

    /// `text` as a single-quoted POSIX shell word.
    fn shell_quote(text: &str) -> String {
        format!("'{}'", text.replace('\'', r"'\''"))
    }

    fn write(path: &Path, contents: &str) {
        std::fs::write(path, contents).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }

    #[test]
    #[ignore = "a long-running environment for the agent validation run (rmp #144), started by hand"]
    #[allow(clippy::too_many_lines, reason = "one linear seed script")]
    fn agent_env() {
        let dir = PathBuf::from(std::env::var_os(ENV_DIR).unwrap_or_else(|| {
            panic!("{ENV_DIR} is not set: name the directory that receives the environment")
        }));
        for stale in [
            "ready",
            "stop",
            "env.sh",
            "schema.json",
            "seed.json",
            "ca.pem",
        ] {
            let _ = std::fs::remove_file(dir.join(stale));
        }
        for fresh in ["bin", "home", "xdg"] {
            let _ = std::fs::remove_dir_all(dir.join(fresh));
            std::fs::create_dir_all(dir.join(fresh)).expect("create the environment directory");
        }
        let bin = dir.join("bin/planner");
        std::fs::copy(env!("CARGO_BIN_EXE_planner"), &bin).expect("copy the planner binary");
        let mut cli = Cli {
            bin: bin.clone(),
            home: dir.join("home"),
            xdg: dir.join("xdg"),
            ca: dir.join("ca.pem"),
            setup: None,
        };

        let mut server = TestServer::start();
        std::fs::copy(server.ca_file(), &cli.ca).expect("copy the server's CA");
        let owner = server.owner_id;
        let bob = server.insert_user("bob", false);

        // A setup token of the owner, on a DEVICE-ID of its own, as `planner auth setup-token`
        // creates one (FR-AUTH-058, FR-AUTH-059); supplied through the environment
        // (FR-AUTH-061). The fixture row stands for the browser login, which an agent run
        // cannot play.
        let device = cli.ok(&["device-id", "show"])["device_id"]
            .as_str()
            .expect("device_id")
            .to_owned();
        let setup_device = "AgentEnvSetupTokenDevice";
        let token = server.insert_setup_token(owner, setup_device);
        cli.ok(&["config", "set-server", &server.url()]);
        cli.setup = Some((token.secret.clone(), setup_device.to_owned()));
        assert_eq!(cli.ok(&["auth", "status"])["logged_in"], true);

        // Seed: tags, a board with two tag columns, a small hierarchy and an Issue card.
        cli.ok_p(&[
            "project",
            "update",
            "--desc",
            "Sandbox project for the CLI agent validation run",
        ]);
        let doing = cli.ok_p(&[
            "tag",
            "create",
            "--name",
            "doing",
            "--color",
            "#1f77b4",
            "--desc",
            "Work in progress",
        ]);
        let review = cli.ok_p(&[
            "tag",
            "create",
            "--name",
            "review",
            "--color",
            "#ff7f0e",
            "--desc",
            "Waiting for review",
        ]);
        let backend = cli.ok_p(&["tag", "create", "--name", "area", "--value", "backend"]);
        let frontend = cli.ok_p(&["tag", "create", "--name", "area", "--value", "frontend"]);
        let board = cli.ok_p(&[
            "board",
            "create",
            "--name",
            "Delivery",
            "--column-tag",
            &id(&doing),
            "--column-tag",
            &id(&review),
        ]);
        let epic = cli.ok_p(&[
            "wi",
            "create",
            "--kind",
            "epic",
            "--title",
            "Account self-service",
            "--desc",
            "Users manage their own accounts without contacting support.",
        ]);
        let feature = cli.ok_p(&[
            "wi",
            "create",
            "--kind",
            "feature",
            "--title",
            "Password reset",
            "--desc",
            "Users who forgot their password can set a new one.",
            "--parent",
            &id(&epic),
        ]);
        let issue = cli.ok_p(&[
            "wi",
            "create",
            "--kind",
            "issue",
            "--title",
            "Staging database is out of disk space",
            "--desc",
            "Deployments to staging fail until the disk is enlarged.",
        ]);
        cli.ok_p(&["wi", "tag", &id(&issue), "--tag", &id(&backend)]);

        let schema = cli.ok(&["schema"]);
        write(
            &dir.join("schema.json"),
            &format!(
                "{}\n",
                serde_json::to_string_pretty(&schema).expect("schema")
            ),
        );
        let env = format!(
            "# planner CLI agent validation environment (rmp #144); source this file.\n\
             export HOME={home}\n\
             export XDG_CONFIG_HOME={xdg}\n\
             export PLANNER_SERVER_URL={url}\n\
             export SSL_CERT_FILE={ca}\n\
             export PLANNER_TOKEN={token}\n\
             export PLANNER_DEVICE_ID={setup_device}\n\
             export PATH={bin_dir}:\"$PATH\"\n",
            home = shell_quote(&cli.home.to_string_lossy()),
            xdg = shell_quote(&cli.xdg.to_string_lossy()),
            url = shell_quote(&server.url()),
            ca = shell_quote(&cli.ca.to_string_lossy()),
            token = shell_quote(&token.secret),
            setup_device = shell_quote(setup_device),
            bin_dir = shell_quote(&dir.join("bin").to_string_lossy()),
        );
        write(&dir.join("env.sh"), &env);
        let seed = json!({
            "project": PROJECT,
            "server_url": server.url(),
            "server_log": server.log_path(),
            "server_pid": server.pid(),
            "harness_pid": std::process::id(),
            "device_id": device,
            "setup_token_device_id": setup_device,
            "users": { "owner": owner, "bob": bob },
            "tags": {
                "doing": doing["id"], "review": review["id"],
                "area::backend": backend["id"], "area::frontend": frontend["id"],
            },
            "board": board,
            "work_items": {
                "epic": epic["id"], "feature": feature["id"], "issue": issue["id"],
            },
        });
        write(
            &dir.join("seed.json"),
            &format!("{}\n", serde_json::to_string_pretty(&seed).expect("seed")),
        );
        write(&dir.join("ready"), &format!("{}\n", server.url()));
        println!(
            "agent environment ready at {}: {}",
            server.url(),
            dir.display()
        );

        let stop = dir.join("stop");
        while !stop.exists() {
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = std::fs::remove_file(&stop);
        let _ = std::fs::remove_file(dir.join("ready"));
        // The server removes its log on drop: keep a copy for the run's post-mortem.
        let _ = std::fs::copy(server.log_path(), dir.join("server-last.log"));
        println!("stop requested: shutting the server down");
        drop(server);
    }
}
