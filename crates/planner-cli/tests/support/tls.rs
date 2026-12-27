//! The https front of the end-to-end test server (testing.md, End-to-end CLI tests; T8).
//!
//! `PLANNER_PUBLIC_URL` is an `https` origin (security.md SE1, SE3) and `planner-server`
//! serves plain HTTP behind a TLS-terminating reverse proxy (operations.md, Caddy). The harness
//! does the same on loopback: [`TlsFront`] terminates TLS with a server certificate signed by a
//! CA generated at run time, and forwards each request to the server's plain-HTTP port with the
//! headers a reverse proxy adds (security.md, Reverse proxy and client address): `X-Forwarded-For`
//! (the TCP peer), `X-Forwarded-Proto: https` and `X-Forwarded-Host`. Forwarded headers sent by
//! the client are dropped, as a proxy that owns them does. The peer, `127.0.0.1`, lies in
//! `PLANNER_TRUSTED_PROXIES`.
//!
//! Each forwarded request carries `Connection: close`, so the server answers one request per
//! connection and the client opens a new one for the next: the front never parses a response.
//!
//! Clients trust the CA through their ordinary trust mechanism: the CLI through
//! `SSL_CERT_FILE`, which rustls-platform-verifier honours on Linux by way of
//! `rustls-native-certs` ([`TlsFront::ca_file`]); the harness's own HTTP client through
//! `reqwest`'s root certificates ([`TlsFront::ca_pem`]).
//!
//! On macOS rustls-platform-verifier asks the Security framework, which reads neither variable
//! and trusts a new CA only through the machine's trust settings, which a test must not change.
//! There the CLI talks to the same front through a second, plain-HTTP loopback port
//! ([`TlsFront::plain_port`]), the only other server URL the CLI accepts (cli.md, `INSECURE_URL`).
//! The front stays the `https` public origin for the server and for the browser the test plays.
//! The CLI derives its pasted-code redirect URI from its server URL, so in a token request the
//! plain port replaces that one value, and only when it is exactly its own, with the public
//! origin's; every other byte is forwarded as on the TLS port.

use std::fmt::Write as _;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// The largest request head the front reads before forwarding (the server's own limit is
/// smaller; a larger head is a broken test).
const MAX_HEAD: usize = 64 * 1024;

/// Request headers the front owns: dropped from the client's request, then set by the front.
const OWNED: [&str; 7] = [
    "x-forwarded-for",
    "x-forwarded-proto",
    "x-forwarded-host",
    "forwarded",
    "connection",
    "keep-alive",
    "proxy-connection",
];

/// A TLS-terminating reverse proxy on `127.0.0.1` in front of a plain-HTTP backend.
pub struct TlsFront {
    port: u16,
    #[cfg(target_os = "macos")]
    plain_port: u16,
    ca_pem: String,
    ca_file: PathBuf,
}

impl TlsFront {
    /// Generates a CA and a server certificate for `127.0.0.1`, writes the CA certificate to
    /// `dir/ca.pem`, binds a free loopback port and serves it on `rt`, forwarding to
    /// `127.0.0.1:<backend>`.
    ///
    /// # Panics
    ///
    /// Panics when a certificate cannot be generated or the port cannot be bound: test support
    /// fails the test loudly.
    #[must_use]
    pub fn start(rt: &Runtime, dir: &Path, backend: u16) -> Self {
        let (ca_pem, chain, key) = certificates();
        let ca_file = dir.join("ca.pem");
        std::fs::write(&ca_file, &ca_pem).expect("write the test CA");
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS versions")
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .expect("the server certificate");
        // HTTP/1.1 only: the front rewrites request heads.
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let (listener, port) = bind_loopback();
        rt.spawn(async move {
            let listener = TcpListener::from_std(listener).expect("tokio listener");
            loop {
                let Ok((stream, peer)) = listener.accept().await else {
                    continue;
                };
                let acceptor = acceptor.clone();
                let host = format!("127.0.0.1:{port}");
                tokio::spawn(async move {
                    // A client that drops the connection is not the front's failure.
                    if let Ok(client) = acceptor.accept(stream).await {
                        let _ = forward(client, peer, &host, backend, None).await;
                    }
                });
            }
        });
        Self {
            port,
            #[cfg(target_os = "macos")]
            plain_port: serve_plain(rt, port, backend),
            ca_pem,
            ca_file,
        }
    }

    /// The port the front listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The plain-HTTP loopback port of the front, for the CLI on macOS (module documentation).
    #[cfg(target_os = "macos")]
    #[must_use]
    pub fn plain_port(&self) -> u16 {
        self.plain_port
    }

    /// The CA certificate (PEM).
    #[must_use]
    pub fn ca_pem(&self) -> &str {
        &self.ca_pem
    }

    /// The file holding the CA certificate (PEM): the value of `SSL_CERT_FILE` for the CLI.
    #[must_use]
    pub fn ca_file(&self) -> &Path {
        &self.ca_file
    }
}

/// A non-blocking listener on a free loopback port, and the port.
fn bind_loopback() -> (StdListener, u16) {
    let listener = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind loopback");
    let port = listener.local_addr().expect("local address").port();
    listener
        .set_nonblocking(true)
        .expect("non-blocking listener");
    (listener, port)
}

/// Serves the plain-HTTP port of the front whose TLS port is `public` (module documentation);
/// returns the port.
#[cfg(target_os = "macos")]
fn serve_plain(rt: &Runtime, public: u16, backend: u16) -> u16 {
    let (listener, port) = bind_loopback();
    let host = format!("127.0.0.1:{public}");
    let redirect = Redirect {
        from: format!("http://127.0.0.1:{port}/oauth/code"),
        to: format!("https://{host}/oauth/code"),
    };
    rt.spawn(async move {
        let listener = TcpListener::from_std(listener).expect("tokio listener");
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                continue;
            };
            let (host, redirect) = (host.clone(), redirect.clone());
            tokio::spawn(async move {
                let _ = forward(stream, peer, &host, backend, Some(&redirect)).await;
            });
        }
    });
    port
}

/// The pasted-code redirect URI of the plain port and the public one that replaces it in a
/// token request (module documentation).
#[derive(Debug, Clone)]
struct Redirect {
    from: String,
    to: String,
}

impl Redirect {
    /// `body`, a form, with a `redirect_uri` equal to `from` replaced by `to`.
    fn apply(&self, body: &[u8]) -> io::Result<Vec<u8>> {
        let body = std::str::from_utf8(body).map_err(io::Error::other)?;
        let sent = reqwest::Url::parse(&format!("form:?{body}")).map_err(io::Error::other)?;
        let mut form = reqwest::Url::parse("form:").map_err(io::Error::other)?;
        form.query_pairs_mut()
            .extend_pairs(sent.query_pairs().map(|(name, value)| {
                if name == "redirect_uri" && value == self.from.as_str() {
                    (name, self.to.as_str().into())
                } else {
                    (name, value)
                }
            }));
        Ok(form.query().unwrap_or_default().as_bytes().to_vec())
    }
}

/// The CA certificate (PEM), the server's chain and its key.
fn certificates() -> (String, Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
    let mut ca = CertificateParams::new(Vec::<String>::new()).expect("CA parameters");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.distinguished_name
        .push(DnType::CommonName, "planner e2e test CA");
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().expect("CA key"))
        .expect("CA certificate");
    let mut leaf = CertificateParams::new(vec!["127.0.0.1".to_owned()]).expect("leaf parameters");
    leaf.distinguished_name
        .push(DnType::CommonName, "planner e2e server");
    leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let leaf_key = KeyPair::generate().expect("server key");
    let cert = leaf.signed_by(&leaf_key, &ca).expect("server certificate");
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    (ca.pem(), vec![cert.der().clone()], key)
}

/// Serves one accepted connection: the first request head rewritten, then the bytes copied both
/// ways until each side ends. With `redirect`, the body of a token request is rewritten too.
async fn forward<S: AsyncRead + AsyncWrite + Unpin>(
    mut client: S,
    peer: SocketAddr,
    host: &str,
    backend: u16,
    redirect: Option<&Redirect>,
) -> io::Result<()> {
    let mut buffer = Vec::with_capacity(4096);
    let end = loop {
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if buffer.len() > MAX_HEAD {
            return Err(io::Error::other("request head too large"));
        }
        let mut chunk = [0_u8; 4096];
        let n = client.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buffer[..end])
        .map_err(|_| io::Error::other("request head is not UTF-8"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let redirect = redirect.filter(|_| request_line.starts_with("POST /api/v1/oauth/token "));
    let mut length = 0;
    let mut out = format!("{request_line}\r\n");
    for line in lines {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        let name = name.trim();
        if redirect.is_some() && name.eq_ignore_ascii_case("content-length") {
            // Set again below, from the rewritten body.
            length = value.trim().parse().map_err(io::Error::other)?;
        } else if !OWNED.iter().any(|owned| name.eq_ignore_ascii_case(owned)) {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    let mut body = buffer[end + 4..].to_vec();
    if let Some(redirect) = redirect {
        let read = body.len();
        if read < length {
            body.resize(length, 0);
            client.read_exact(&mut body[read..]).await?;
        }
        body = redirect.apply(&body)?;
        let _ = write!(out, "Content-Length: {}\r\n", body.len());
    }
    let _ = write!(
        out,
        "X-Forwarded-For: {}\r\nX-Forwarded-Proto: https\r\nX-Forwarded-Host: {host}\r\n\
         Connection: close\r\n\r\n",
        peer.ip()
    );
    let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, backend)).await?;
    server.write_all(out.as_bytes()).await?;
    // The body bytes read with the head, or the whole rewritten body.
    server.write_all(&body).await?;
    tokio::io::copy_bidirectional(&mut client, &mut server).await?;
    Ok(())
}
