//! The start cost of a command that opens a TLS connection (cli.md C30, security.md SE18).

/// How often `name` occurs in `bytes`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn occurrences(bytes: &[u8], name: &[u8]) -> usize {
    bytes.windows(name.len()).filter(|w| *w == name).count()
}

/// security.md SE18: AWS-LC is built without its CPU jitter entropy source, whose start-up
/// measurement cost each command over 20 ms of CPU. The build option is not officially supported
/// by `aws-lc-sys`, so this looks at what was built, not at the option: the `planner` binary holds
/// no function of the jitter library (`jent_…`).
///
/// It reads the symbol names, which a test build keeps. `RAND_bytes`, the generator that the source
/// seeds, shows that they are there; a stripped binary (`--release`) shows nothing and passes.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn se18_the_cli_is_built_without_the_cpu_jitter_entropy_source() {
    let binary = std::fs::read(env!("CARGO_BIN_EXE_planner")).expect("read the planner binary");
    assert!(
        occurrences(&binary, b"_RAND_bytes") > 0 || !cfg!(debug_assertions),
        "no AWS-LC symbol in the test build of planner: this test no longer sees what was built"
    );
    assert_eq!(
        occurrences(&binary, b"jent_entropy_init"),
        0,
        "AWS-LC was built with CPU jitter entropy: AWS_LC_SYS_NO_JITTER_ENTROPY of \
         .cargo/config.toml did not reach the build of aws-lc-sys"
    );
}
