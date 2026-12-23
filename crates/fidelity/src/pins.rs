//! `SHA256SUMS` files: the pin of a frame set. Each line is `<64 hex digits>  <relative path>`.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use sha2::{Digest, Sha256};

/// The name of the pin file inside a frame folder.
pub const SUMS: &str = "SHA256SUMS";

/// The SHA-256 of `bytes` as 64 lower-case hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A path that stays inside its folder: relative, `/`-separated, no `..`, no root or drive.
pub fn safe_relative(p: &str) -> bool {
    !p.is_empty() && !p.contains('\\') && !p.contains(':') && Path::new(p).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Parses a `SHA256SUMS` text into path to hash.
///
/// # Errors
/// A malformed line, an unsafe path or a path given twice.
pub fn parse_sums(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim_end())) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (hash, path) = line.split_once(char::is_whitespace).ok_or_else(|| format!("{SUMS}:{n}: expected `<sha256>  <path>`"))?;
        // `sha256sum` writes two spaces, or a space and `*` for binary mode.
        let path = path.trim_start().trim_start_matches('*');
        if !is_hex64(hash) {
            return Err(format!("{SUMS}:{n}: the hash must be 64 lower-case hex digits"));
        }
        if !safe_relative(path) {
            return Err(format!("{SUMS}:{n}: `{path}` is not a relative path inside the folder"));
        }
        if out.insert(path.to_string(), hash.to_string()).is_some() {
            return Err(format!("{SUMS}:{n}: `{path}` is listed twice"));
        }
    }
    Ok(out)
}

/// Reads `dir/SHA256SUMS`.
///
/// # Errors
/// The file is missing or malformed.
pub fn read_sums(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = dir.join(SUMS);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e} (every frame folder needs a {SUMS} pin file)", path.display()))?;
    parse_sums(&text)
}

/// The `SHA256SUMS` text for `entries` (path, hash), sorted by path.
pub fn format_sums(entries: &BTreeMap<String, String>) -> String {
    entries.iter().map(|(p, h)| format!("{h}  {p}\n")).collect()
}

/// Reads `dir/rel` and checks it against its pin.
///
/// # Errors
/// The path is not pinned, cannot be read, or its hash differs from the pin.
pub fn read_pinned(dir: &Path, rel: &str, sums: &BTreeMap<String, String>) -> Result<Vec<u8>, String> {
    let want = sums.get(rel).ok_or_else(|| format!("{}: `{rel}` is not listed in {SUMS}", dir.display()))?;
    let bytes = std::fs::read(dir.join(rel)).map_err(|e| format!("{}: {e}", dir.join(rel).display()))?;
    let got = sha256_hex(&bytes);
    if &got != want {
        return Err(format!("{}: `{rel}` has SHA-256 {got}, but {SUMS} pins {want}", dir.display()));
    }
    Ok(bytes)
}
