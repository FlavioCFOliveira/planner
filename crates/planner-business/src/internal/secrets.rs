//! The random secrets, digests and encodings of sessions, CSRF tokens, CLI tokens and the
//! OIDC login (security.md SE2, SE3, SE4, OIDC login).
//!
//! Random bytes come from `rand::fill`, which draws from the thread-local CSPRNG.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// 32 bytes from the CSPRNG (security.md: session id, CSRF token, token secret, `state`,
/// `nonce`, PKCE verifier).
#[must_use]
pub fn random_32() -> [u8; 32] {
    let mut bytes = [0_u8; 32];
    rand::fill(&mut bytes);
    bytes
}

/// base64url without padding [S40 §5] of `bytes`.
#[must_use]
pub fn base64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// SHA-256 of `bytes`.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Whether `a` equals `b`, compared in constant time for equal lengths (security.md, CSRF,
/// step 2). The lengths are not secret: a synchronizer token is always 43 characters.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y));
    // `black_box` keeps the optimiser from short-circuiting the fold.
    std::hint::black_box(diff) == 0
}
