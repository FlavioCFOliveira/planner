//! The loopback hand-back on macOS (cli.md, Hand-back). The CLI opens no browser there (cli.md,
//! Browser opening: future scope) and prints the pasted-code URL only, so no fake opener can
//! record the URL of the browser. Its loopback listener runs all the same: the tests read the
//! listener's port from the operating system and build the URL the CLI hands to a browser, which
//! differs from the printed one in `redirect_uri` alone.
#![cfg(target_os = "macos")]

use std::process::Command;

/// `printed`, the URL of the `login_url` line of the running process `pid`, with the redirect
/// URI of the process's loopback listener.
#[must_use]
#[track_caller]
pub fn browser_url(pid: u32, printed: &str) -> String {
    let redirect = format!("http://127.0.0.1:{}/callback", listener_port(pid));
    let mut url = reqwest::Url::parse(printed).expect("the printed URL");
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(name, value)| {
            let value = if name == "redirect_uri" {
                redirect.clone()
            } else {
                value.into_owned()
            };
            (name.into_owned(), value)
        })
        .collect();
    url.query_pairs_mut().clear().extend_pairs(pairs);
    url.into()
}

/// The only TCP port process `pid` listens on, which must be on 127.0.0.1 (RFC 8252 §8.3). The
/// listener is bound before the `login_url` line is printed.
#[track_caller]
fn listener_port(pid: u32) -> u16 {
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pid.to_string()])
        .args(["-iTCP", "-sTCP:LISTEN", "-Fn"])
        .output()
        .expect("run lsof");
    let text = String::from_utf8(output.stdout).expect("lsof prints UTF-8");
    let names: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix('n')).collect();
    let [name] = names[..] else {
        panic!("process {pid} listens on one port: {text:?}");
    };
    name.strip_prefix("127.0.0.1:")
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("a 127.0.0.1 listener: {name}"))
}
