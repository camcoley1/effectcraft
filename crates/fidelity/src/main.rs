//! `effectcraft-fidelity`: render the After Effects test corpus on the CPU, or compare two frame
//! folders.
//!
//! ```text
//! effectcraft-fidelity render [--corpus corpus/aep] [--lock crates/aep/tests/fixtures/corpus.lock]
//!                             [--out fidelity/effectcraft] [--samples 3] [--scale 1] [--only FILE]...
//! effectcraft-fidelity compare --reference DIR --candidate DIR [--out DIR] [--tolerance 2] [--top 40]
//! ```
//!
//! `render` reads only the projects the lock file pins, and only when their SHA-256 matches.
//! `compare` reads only frames listed with their hash in each folder's `SHA256SUMS`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use effectcraft_fidelity::compare::{self, Tolerance};
use effectcraft_fidelity::frames::{self, Plan};
use effectcraft_fidelity::pins;

const USAGE: &str = "usage: effectcraft-fidelity render [--corpus DIR] [--lock FILE] [--out DIR] [--samples N] [--scale S] [--only FILE]...\n       effectcraft-fidelity compare --reference DIR --candidate DIR [--out DIR] [--tolerance LEVELS] [--top N]";

/// The projects of the lock file (`aep/<name>.aep` or `.aepx` lines; inputs and other files are
/// left out) with their pinned hashes, and its commit.
fn read_lock(lock: &Path) -> Result<(Vec<(String, String)>, Option<String>), String> {
    let text = std::fs::read_to_string(lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    let mut commit = None;
    let mut files = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some(c) = line.strip_prefix("commit ") {
            commit = Some(c.trim().to_string());
        } else if let Some((hash, path)) = line.split_once(char::is_whitespace)
            && let Some(name) = path.trim().strip_prefix("aep/")
            && !name.contains('/')
            && (name.ends_with(".aep") || name.ends_with(".aepx"))
        {
            files.push((name.to_string(), hash.to_string()));
        }
    }
    Ok((files, commit))
}

struct Args {
    flags: Vec<(String, String)>,
}

impl Args {
    fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut flags = Vec::new();
        while let Some(a) = it.next() {
            let key = a.strip_prefix("--").ok_or_else(|| format!("unexpected argument `{a}`\n{USAGE}"))?.to_string();
            let val = it.next().ok_or_else(|| format!("--{key} needs a value\n{USAGE}"))?;
            flags.push((key, val));
        }
        Ok(Args { flags })
    }
    fn get(&self, key: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    fn all(&self, key: &str) -> Vec<String> {
        self.flags.iter().filter(|(k, _)| k == key).map(|(_, v)| v.clone()).collect()
    }
    fn path(&self, key: &str, default: &str) -> PathBuf {
        PathBuf::from(self.get(key).unwrap_or(default))
    }
    fn num<T: std::str::FromStr>(&self, key: &str, default: T) -> Result<T, String> {
        self.get(key).map_or(Ok(default), |v| v.parse().map_err(|_| format!("--{key}: `{v}` is not a number")))
    }
}

fn render(a: &Args) -> Result<(), String> {
    let corpus = a.path("corpus", "corpus/aep");
    let out = a.path("out", "fidelity/effectcraft");
    let (pinned, commit) = read_lock(&a.path("lock", "crates/aep/tests/fixtures/corpus.lock"))?;
    let only = a.all("only");
    let mut files = Vec::new();
    for (name, hash) in pinned.iter().filter(|(n, _)| only.is_empty() || only.contains(n)) {
        let bytes = std::fs::read(corpus.join(name)).map_err(|e| format!("{}: {e} (run `cargo xtask aep-corpus`)", corpus.join(name).display()))?;
        if &pins::sha256_hex(&bytes) != hash {
            return Err(format!("{}: does not match the hash the lock file pins; not rendered", corpus.join(name).display()));
        }
        files.push(name.clone());
    }
    let plan = Plan { samples: a.num("samples", 3)?, scale: a.num("scale", 1.0)? };
    let m = frames::render_corpus(&corpus, &files, &out, &plan, commit)?;
    let failed: Vec<_> = m.files.iter().filter_map(|f| f.error.as_ref().map(|e| format!("{}: {e}", f.file))).collect();
    println!(
        "rendered {} frames of {} compositions from {} files into {}",
        m.frames.len(),
        m.files.iter().map(|f| f.comps).sum::<usize>(),
        m.files.len(),
        out.display()
    );
    for f in &failed {
        println!("not rendered: {f}");
    }
    Ok(())
}

fn compare(a: &Args) -> Result<(), String> {
    let reference = a.get("reference").ok_or_else(|| format!("compare needs --reference\n{USAGE}"))?;
    let candidate = a.get("candidate").ok_or_else(|| format!("compare needs --candidate\n{USAGE}"))?;
    let tol = Tolerance { levels: a.num("tolerance", Tolerance::default().levels)? };
    let r = compare::compare_dirs(Path::new(reference), Path::new(candidate), tol)?;
    let md = compare::to_markdown(&r, a.num("top", 40)?);
    if let Some(out) = a.get("out") {
        let out = Path::new(out);
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let json = serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?;
        std::fs::write(out.join("compare.json"), json).map_err(|e| format!("{}: {e}", out.display()))?;
        std::fs::write(out.join("compare.md"), &md).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    print!("{md}");
    Ok(())
}

fn main() -> ExitCode {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let res = Args::parse(it).and_then(|a| match cmd.as_str() {
        "render" => render(&a),
        "compare" => compare(&a),
        _ => Err(USAGE.to_string()),
    });
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("effectcraft-fidelity: {e}");
            ExitCode::FAILURE
        }
    }
}
