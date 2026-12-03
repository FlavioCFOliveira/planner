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
//!
//! The own stylesheets (`css/*.css`) name other assets by their path below `assets/`
//! (`url("vendor/tabler-icons/ti-check.svg")`). Each `url()` of such a stylesheet is replaced by
//! the `/static/<URL name>` of the asset it names before the stylesheet is hashed, and the
//! rewritten body is the one embedded; a `url()` naming no embedded asset (a `data:` URL
//! included) fails the build (architecture.md, Tabler CSS icon overrides).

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

    // Assets named by `url()` in the own stylesheets are built first, so that their URL names
    // are known when the stylesheets are rewritten.
    let (stylesheets, others): (Vec<PathBuf>, Vec<PathBuf>) = files
        .into_iter()
        .partition(|path| is_own_stylesheet(&logical_path(&assets_dir, path)));

    let mut by_url: BTreeMap<String, String> = BTreeMap::new();
    let mut assets = Vec::with_capacity(stylesheets.len() + others.len());
    let mut add = |asset: Asset, assets: &mut Vec<Asset>| {
        if let Some(previous) = by_url.insert(asset.url_name.clone(), asset.logical.clone()) {
            panic!(
                "assets `{previous}` and `{}` share the URL name `{}`",
                asset.logical, asset.url_name
            );
        }
        assets.push(asset);
    };
    for source in others {
        let logical = logical_path(&assets_dir, &source);
        let body = fs::read(&source).unwrap_or_else(|e| panic!("read {}: {e}", source.display()));
        let asset = build_asset(&out_assets, logical, &body, source);
        add(asset, &mut assets);
    }
    let urls: BTreeMap<String, String> = assets
        .iter()
        .map(|a| (a.logical.clone(), format!("/static/{}", a.url_name)))
        .collect();
    let out_rewritten = out_dir.join("rewritten");
    for source in stylesheets {
        let logical = logical_path(&assets_dir, &source);
        let text = fs::read_to_string(&source)
            .unwrap_or_else(|e| panic!("read {}: {e}", source.display()));
        let body = rewrite_urls(&logical, &text, &urls);
        let target = out_rewritten.join(&logical);
        fs::create_dir_all(target.parent().expect("rewritten parent"))
            .expect("create OUT_DIR/rewritten");
        fs::write(&target, &body).expect("write rewritten stylesheet");
        let asset = build_asset(&out_assets, logical, body.as_bytes(), target);
        add(asset, &mut assets);
    }
    assets.sort_by(|a, b| a.logical.cmp(&b.logical));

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

/// The path of `source` below `assets/`, with `/` separators (`css/planner.css`).
fn logical_path(assets_dir: &Path, source: &Path) -> String {
    source
        .strip_prefix(assets_dir)
        .expect("asset below assets/")
        .components()
        .map(|c| c.as_os_str().to_str().expect("UTF-8 asset path"))
        .collect::<Vec<_>>()
        .join("/")
}

/// True for an own stylesheet, whose `url()` references are rewritten: a `.css` file directly
/// below `assets/css/`.
fn is_own_stylesheet(logical: &str) -> bool {
    logical.strip_prefix("css/").is_some_and(|name| {
        !name.contains('/')
            && Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
    })
}

/// `text` with every `url(...)` replaced by `url("/static/<URL name>")` of the asset whose path
/// below `assets/` it names. Panics on a `url()` naming no embedded asset.
fn rewrite_urls(logical: &str, text: &str, urls: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("url(") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let inner_start = "url(".len();
        let close = tail
            .find(')')
            .unwrap_or_else(|| panic!("`{logical}`: unclosed url("));
        let target = tail[inner_start..close]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'');
        let Some(url) = urls.get(target) else {
            panic!("`{logical}`: url({target}) names no embedded asset");
        };
        out.push_str("url(\"");
        out.push_str(url);
        out.push_str("\")");
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Hashes, names and precompresses one asset whose bytes are `body`; `source` is the file the
/// generated code embeds (the asset itself, or the rewritten stylesheet).
fn build_asset(out_assets: &Path, logical: String, body: &[u8], source: PathBuf) -> Asset {
    let digest = Sha256::digest(body);
    let mut hex = String::with_capacity(64);
    for byte in &digest {
        write!(hex, "{byte:02x}").expect("write to String");
    }

    let file_name = logical.rsplit('/').next().expect("file name");
    let (stem, ext) = file_name
        .rsplit_once('.')
        .unwrap_or_else(|| panic!("asset `{logical}` has no extension"));
    let url_name = format!("{stem}.{}.{ext}", &hex[..NAME_HASH_HEX]);
    let content_type = content_type(ext)
        .unwrap_or_else(|| panic!("asset `{logical}`: no content type for the extension `{ext}`"));

    let br_body = brotli_body(body);
    let br = (br_body.len() < body.len()).then(|| {
        let path = out_assets.join(format!("{url_name}.br"));
        fs::write(&path, &br_body).expect("write brotli body");
        path
    });
    let gz_body = gzip_body(body);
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
