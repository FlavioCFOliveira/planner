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
//! `SSL_CERT_FILE` ([`TlsFront::ca_file`]; cli.md, Server certificate); the harness's own HTTP
//! client through `reqwest`'s root certificates ([`TlsFront::ca_pem`]).

use std::fmt::Write as _;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener as StdListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
        let listener = StdListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind loopback");
        let port = listener.local_addr().expect("local address").port();
        listener
            .set_nonblocking(true)
            .expect("non-blocking listener");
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
                    let _ = forward(acceptor, stream, peer, &host, backend).await;
                });
            }
        });
        Self {
            port,
            ca_pem,
            ca_file,
        }
    }

    /// The port the front listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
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

/// The certificate (PEM) of a new CA that signed no server's certificate.
#[must_use]
pub fn unrelated_ca() -> String {
    certificates().0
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

/// Serves one connection: TLS handshake, the first request head rewritten, then the bytes
/// copied both ways until each side ends.
async fn forward(
    acceptor: TlsAcceptor,
    stream: TcpStream,
    peer: SocketAddr,
    host: &str,
    backend: u16,
) -> io::Result<()> {
    let mut client = acceptor.accept(stream).await?;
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
    let mut out = format!("{request_line}\r\n");
    for line in lines {
        let name = line.split_once(':').map_or(line, |(n, _)| n).trim();
        if !OWNED.iter().any(|owned| name.eq_ignore_ascii_case(owned)) {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    let _ = write!(
        out,
        "X-Forwarded-For: {}\r\nX-Forwarded-Proto: https\r\nX-Forwarded-Host: {host}\r\n\
         Connection: close\r\n\r\n",
        peer.ip()
    );
    let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, backend)).await?;
    server.write_all(out.as_bytes()).await?;
    // The body bytes read with the head.
    server.write_all(&buffer[end + 4..]).await?;
    tokio::io::copy_bidirectional(&mut client, &mut server).await?;
    Ok(())
}
