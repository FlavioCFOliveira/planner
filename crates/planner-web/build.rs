//! Embeds and precompresses the WEBSITE static assets at build time (architecture.md A5, A13;
//! web-api.md W7).
//!
//! Every file under `assets/`, except `SHA256SUMS` and the `*.LICENSE` files of the vendored
//! libraries, is hashed with SHA-256 and given the URL name `<stem>.<first 8 hex>.<ext>`
//! (`css/planner.css` → `planner.1a2b3c4d.css`), so a changed asset gets a new URL and can be
//! cached indefinitely. Its brotli (quality 11) and gzip (level 9) bodies are written into
//! `OUT_DIR/assets/`; a compressed body is kept only when it is smaller than the original.
//! `OUT_DIR/assets_gen.rs` holds the `match`-based lookups that `src/assets.rs` includes; the
//! identity, brotli and gzip bodies are embedded with `include_bytes!`. Nothing generated is
//! committed.
//!
//! The build fails on an asset extension without a known content type, and when two assets
//! would share one URL name (URL names are flat: `/static/{name}`).

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

/// Brotli quality and window of the precompressed bodies (A13: maximum compression, paid once
/// at build time).
const BROTLI_QUALITY: i32 = 11;
const BROTLI_LGWIN: i32 = 22;

/// gzip level of the precompressed bodies.
const GZIP_LEVEL: u32 = 9;

/// Number of hex digits of the SHA-256 in a URL name.
const NAME_HASH_HEX: usize = 8;

/// Number of hex digits of the SHA-256 in an `ETag`.
const ETAG_HASH_HEX: usize = 16;

/// One embedded asset, as the generator sees it.
struct Asset {
    /// Path below `assets/` with `/` separators, the name templates use (`css/planner.css`).
    logical: String,
    /// URL name served at `/static/{name}` (`planner.1a2b3c4d.css`).
    url_name: String,
    /// Absolute path of the source file.
    source: PathBuf,
    /// Absolute path of the brotli body, when smaller than the source.
    br: Option<PathBuf>,
    /// Absolute path of the gzip body, when smaller than the source.
    gz: Option<PathBuf>,
    /// `Content-Type` of the asset.
    content_type: &'static str,
    /// Leading hex digits of the SHA-256 of the source, for the `ETag`s.
    etag_hash: String,
}

fn main() {
    println!("cargo::rerun-if-changed=assets");
    println!("cargo::rerun-if-changed=build.rs");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let assets_dir = manifest_dir.join("assets");
    let out_assets = out_dir.join("assets");
    fs::create_dir_all(&out_assets).expect("create OUT_DIR/assets");

    let mut files = Vec::new();
    collect(&assets_dir, &mut files);
    files.sort();

    let mut by_url: BTreeMap<String, String> = BTreeMap::new();
    let mut assets = Vec::with_capacity(files.len());
    for source in files {
        let asset = build_asset(&assets_dir, &out_assets, source);
        if let Some(previous) = by_url.insert(asset.url_name.clone(), asset.logical.clone()) {
            panic!(
                "assets `{previous}` and `{}` share the URL name `{}`",
                asset.logical, asset.url_name
            );
        }
        assets.push(asset);
    }

    let generated = generate(&assets);
    fs::write(out_dir.join("assets_gen.rs"), generated).expect("write assets_gen.rs");
}

/// Collects every embeddable file below `dir`, recursively.
fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("read directory entry").path();
        if path.is_dir() {
            collect(&path, files);
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_else(|| panic!("asset file name is not UTF-8: {}", path.display()));
        // Checksums and licence files are vendoring records, not served assets (task #47).
        if file_name == "SHA256SUMS" || file_name.ends_with(".LICENSE") {
            continue;
        }
        files.push(path);
    }
}

/// Hashes, names and precompresses one asset.
fn build_asset(assets_dir: &Path, out_assets: &Path, source: PathBuf) -> Asset {
    let body = fs::read(&source).unwrap_or_else(|e| panic!("read {}: {e}", source.display()));
    let logical = source
        .strip_prefix(assets_dir)
        .expect("asset below assets/")
        .components()
        .map(|c| c.as_os_str().to_str().expect("UTF-8 asset path"))
        .collect::<Vec<_>>()
        .join("/");

    let digest = Sha256::digest(&body);
    let mut hex = String::with_capacity(64);
    for byte in &digest {
        write!(hex, "{byte:02x}").expect("write to String");
    }

    let file_name = source
        .file_name()
        .and_then(|n| n.to_str())
        .expect("UTF-8 file name");
    let (stem, ext) = file_name
        .rsplit_once('.')
        .unwrap_or_else(|| panic!("asset `{logical}` has no extension"));
    let url_name = format!("{stem}.{}.{ext}", &hex[..NAME_HASH_HEX]);
    let content_type = content_type(ext)
        .unwrap_or_else(|| panic!("asset `{logical}`: no content type for the extension `{ext}`"));

    let br_body = brotli_body(&body);
    let br = (br_body.len() < body.len()).then(|| {
        let path = out_assets.join(format!("{url_name}.br"));
        fs::write(&path, &br_body).expect("write brotli body");
        path
    });
    let gz_body = gzip_body(&body);
    let gz = (gz_body.len() < body.len()).then(|| {
        let path = out_assets.join(format!("{url_name}.gz"));
        fs::write(&path, &gz_body).expect("write gzip body");
        path
    });

    Asset {
        logical,
        url_name,
        source,
        br,
        gz,
        content_type,
        etag_hash: hex[..ETAG_HASH_HEX].to_owned(),
    }
}

/// The `Content-Type` of an asset extension.
fn content_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

/// Brotli body at quality 11.
fn brotli_body(body: &[u8]) -> Vec<u8> {
    let params = brotli::enc::BrotliEncoderParams {
        quality: BROTLI_QUALITY,
        lgwin: BROTLI_LGWIN,
        ..Default::default()
    };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut &body[..], &mut out, &params).expect("brotli compression");
    out
}

/// gzip body at level 9; `GzEncoder` writes a zero modification time, so the output is
/// reproducible.
fn gzip_body(body: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::new(GZIP_LEVEL));
    encoder.write_all(body).expect("gzip compression");
    encoder.finish().expect("gzip compression")
}

/// Renders `assets_gen.rs`.
fn generate(assets: &[Asset]) -> String {
    let mut out = String::new();
    out.push_str("// Generated by planner-web/build.rs; do not edit.\n\n");
    for (i, asset) in assets.iter().enumerate() {
        let opt = |path: &Option<PathBuf>| match path {
            Some(p) => format!("Some(include_bytes!({:?}))", p.display().to_string()),
            None => "None".to_owned(),
        };
        let _ = writeln!(
            out,
            "/// `{logical}`.\nstatic ASSET_{i}: Asset = Asset {{\n    body: include_bytes!({source:?}),\n    \
             br: {br},\n    gz: {gz},\n    content_type: {ct:?},\n    \
             etag: \"\\\"{h}\\\"\",\n    etag_br: \"\\\"{h}.br\\\"\",\n    etag_gz: \"\\\"{h}.gz\\\"\",\n}};\n",
            logical = asset.logical,
            source = asset.source.display().to_string(),
            br = opt(&asset.br),
            gz = opt(&asset.gz),
            ct = asset.content_type,
            h = asset.etag_hash,
        );
    }

    out.push_str("/// The asset served under the URL name `name`, if any.\n");
    out.push_str("fn lookup(name: &str) -> Option<&'static Asset> {\n    match name {\n");
    for (i, asset) in assets.iter().enumerate() {
        let _ = writeln!(out, "        {:?} => Some(&ASSET_{i}),", asset.url_name);
    }
    out.push_str("        _ => None,\n    }\n}\n\n");

    out.push_str(
        "/// The `/static/{name}` URL of the asset whose path below `assets/` is `logical`\n\
         /// (`css/planner.css`), or `None` for an unknown asset.\n\
         #[must_use]\n\
         pub fn asset_url(logical: &str) -> Option<&'static str> {\n    match logical {\n",
    );
    for asset in assets {
        let _ = writeln!(
            out,
            "        {:?} => Some({:?}),",
            asset.logical,
            format!("/static/{}", asset.url_name)
        );
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out
}
