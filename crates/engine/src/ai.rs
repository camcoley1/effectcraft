//! The connection to the optional local AI helper (feature `sidecar`): the `craft-ai` process
//! from craft-suite, reached through [`effectcraft_sidecar`].
//!
//! | command | menu | what it does |
//! |---|---|---|
//! | `ai.status` | (none) | asks the helper; `{connected, probing, port, version, protocol, features, featureStates, reason}` |
//! | `ai.connect {port=9877}` | Effect | connects to the helper (on another port) |
//! | `ai.echo` | (none) | the protocol test job on the selected layers |
//! | `ai.captions` | Effect | kinetic captions from a layer's speech ([`captions`]) |
//!
//! A job kind the engine cannot apply is refused before the helper is asked ([`APPLIED_KINDS`]).
//!
//! `ai.echo` is disabled with a reason while no compatible helper is connected ([`NOT_CONNECTED`],
//! a protocol mismatch, a helper without the feature). `enabled()` only reads the cached
//! handshake. In a host that must not block ([`AiState::background`], the desktop app) the
//! handshake runs on a worker thread and [`poll`] takes its answer, so no socket I/O happens on
//! the UI thread.
//!
//! A job ([`start_job`]) records a [`Fingerprint`] of its target layers, asks the helper to write
//! its result into a new folder `<cache>/AI/<job>/` and runs as a background task
//! ([`Session::spawn_task`]: Window ▸ Progress, `jobs.list`, `jobs.cancel`). The result is applied
//! on the session's thread when the task finishes, and only if:
//!
//! - the task was not cancelled: a cancel that arrives before the result is applied wins, also
//!   when the result is ready ([`Session::poll_jobs`] drops it unapplied);
//! - the project was not replaced (New, Open, Revert, Close drop the project's tasks);
//! - the fingerprint still holds: the comp and every target layer (and the item it shows) are as
//!   they were when the job started.
//!
//! The result is applied as one undo step: every step edits the same copy of the project, so a
//! failing step leaves the project, the undo history and the editor state as they were
//! ([`apply_atomic`]). Whatever happens, the job folder is removed when the job ends (applied,
//! failed, stopped, stale): results are read into memory first, within [`MAX_ECHO_BYTES`].

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use effectcraft_project::{Comp, Item, ItemId, Layer, LayerId, Marker, Project};
use effectcraft_sidecar::{DEFAULT_PORT, Hello, JobRequest, Limits, SidecarClient, SidecarError};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, b_p, bad, has_layers, layers_p};
use crate::jobs::Apply;
use crate::tracking::lock;
use crate::{EditorState, EngineError, Result, Session};

/// Why the AI commands are disabled when no helper answers.
pub(crate) const NOT_CONNECTED: &str = "AI helper not running (start craft-ai: craft-suite/sidecar/run.sh, then Effect ▸ Connect AI Helper)";

/// The job kinds whose results this build can apply. A helper may offer more; they are refused
/// here before the helper is asked.
pub const APPLIED_KINDS: &[&str] = &["echo", "transcribe"];

/// The largest echo result file read back.
pub const MAX_ECHO_BYTES: u64 = 1 << 20;

/// How many names [`create_job_dir`] tries before it gives up.
const JOB_DIR_TRIES: u32 = 16;

/// The helper connection's state, kept by the session.
pub struct AiState {
    /// The last handshake: `Ok` = a compatible helper, `Err` = why AI commands are disabled.
    /// `None` = never asked.
    pub hello: Option<std::result::Result<Hello, String>>,
    pub port: u16,
    pub limits: Limits,
    /// Where the `AI` job folders go; `None` = Settings ▸ Disk's media cache folder, or the
    /// system's temporary folder.
    pub cache_root: Option<PathBuf>,
    /// The host must never wait on the helper (the desktop app, whose session lives on the UI
    /// thread): handshakes run on a worker thread and `wait` is ignored.
    pub background: bool,
    /// A handshake running on a worker thread.
    pub probe: Option<Probe>,
    /// The token sent to the helper; `None` = read the helper's token file at each request (a
    /// restarted helper writes a new one). Tests set one so they never read the real file.
    pub token: Option<String>,
}

impl Default for AiState {
    fn default() -> Self {
        Self { hello: None, port: DEFAULT_PORT, limits: Limits::default(), cache_root: None, background: false, probe: None, token: None }
    }
}

/// A background handshake; `announce` = say how it went (it came from `ai.connect`).
pub struct Probe {
    result: Arc<Mutex<Option<std::result::Result<Hello, String>>>>,
    announce: bool,
    /// The client being asked: when `ai.connect` has installed another one meanwhile, the answer
    /// is stale and the new client is asked next (one probe in flight at a time).
    client: Arc<dyn SidecarClient>,
}

fn same_client(a: &Arc<dyn SidecarClient>, b: &Arc<dyn SidecarClient>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

/// What a job's result depends on; [`Fingerprint::check`] tells whether it still holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Fingerprint {
    pub comp: ItemId,
    /// The comp's size, pixel aspect, frame rate and duration.
    pub settings: (u32, u32, f64, effectcraft_time::FrameRate, effectcraft_time::Tick),
    /// Each target layer as it was, with the item it shows.
    pub layers: Vec<(Layer, Option<Item>)>,
}

fn comp_settings(c: &Comp) -> (u32, u32, f64, effectcraft_time::FrameRate, effectcraft_time::Tick) {
    (c.width, c.height, c.pixel_aspect, c.frame_rate, c.duration)
}

impl Fingerprint {
    fn capture(p: &Project, comp: ItemId, layers: &[LayerId]) -> Option<Fingerprint> {
        let c = p.comp(comp)?;
        let layers = layers.iter().filter_map(|l| c.layer(*l)).map(|l| (l.clone(), l.source.item().and_then(|i| p.item(i)).cloned())).collect();
        Some(Fingerprint { comp, settings: comp_settings(c), layers })
    }

    /// `Err(why)` when the comp or a target layer (or what it shows) changed since the job started.
    pub fn check(&self, p: &Project) -> std::result::Result<(), String> {
        let Some(c) = p.comp(self.comp) else { return Err("the composition was deleted".into()) };
        if comp_settings(c) != self.settings {
            return Err("the composition settings changed".into());
        }
        for (was, item) in &self.layers {
            let Some(now) = c.layer(was.id) else { return Err(format!("layer `{}` was deleted", was.name)) };
            if now != was {
                return Err(format!("layer `{}` changed", was.name));
            }
            if now.source.item().and_then(|i| p.item(i)) != item.as_ref() {
                return Err(format!("what layer `{}` shows changed", was.name));
            }
        }
        Ok(())
    }
}

/// The helper is connected, speaks our protocol and offers `feature`.
pub(crate) fn helper_ready(s: &Session, feature: &str) -> std::result::Result<(), String> {
    if s.sidecar.is_none() {
        return Err(NOT_CONNECTED.into());
    }
    match &s.ai.hello {
        None if s.ai.probe.is_some() => Err("contacting the AI helper...".into()),
        None => Err(NOT_CONNECTED.into()),
        Some(Err(why)) => Err(why.clone()),
        Some(Ok(h)) if !h.has(feature) => Err(match h.states.get(feature) {
            Some(st) if st.state == "checking" => format!("the AI helper is checking the {feature} model..."),
            Some(st) => format!("{feature} is unavailable in the AI helper: {}", st.reason.as_deref().unwrap_or(&st.state)),
            None => format!("the AI helper (version {}) does not provide `{feature}`", h.version),
        }),
        Some(Ok(_)) => Ok(()),
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "ai.status",
            label: "AI Helper Status",
            menu: &[],
            shortcut: None,
            alt_shortcuts: &[],
            params: "{} → {connected, probing, port, version, protocol, needProtocol, features, featureStates, appliedKinds, reason}",
            enabled: always,
            run: status,
            journal: false,
        },
        CommandSpec {
            id: "ai.connect",
            label: "Connect AI Helper",
            menu: &["Effect"],
            shortcut: None,
            alt_shortcuts: &[],
            params: "{port? (1…65535, default 9877)} → the same as ai.status",
            enabled: always,
            run: connect,
            journal: false,
        },
        CommandSpec {
            id: "ai.echo",
            label: "AI Helper Echo Test",
            menu: &[],
            shortcut: None,
            alt_shortcuts: &[],
            params: "{comp?, layers? (default: the selected layers), steps? (helper progress steps), failStep? (2: fail the second apply step, a test), wait?: bool} → {job} or (wait) {layers, file}",
            enabled: |s| {
                helper_ready(s, "echo")?;
                has_layers(s)
            },
            run: echo,
            journal: true,
        },
    ]
}

// ---------- connection ----------

/// Handshake again with the installed client, or (none installed) with a helper on the
/// configured port, and cache the outcome for the commands' `enabled`. With
/// [`AiState::background`] it runs on a worker thread and [`poll`] picks it up.
pub fn refresh(s: &mut Session, announce: bool) {
    if s.sidecar.is_none() {
        s.sidecar = tcp_client(s.ai.port, s.ai.limits, s.ai.token.clone());
    }
    let Some(client) = s.sidecar.clone() else {
        s.ai.hello = Some(Err(NOT_CONNECTED.into()));
        return;
    };
    if !s.ai.background {
        s.ai.hello = Some(handshake(&*client));
        return;
    }
    // one probe at a time: a probe of an older client is left to finish, its answer is dropped
    // and this client is asked then ([`poll`])
    if let Some(p) = s.ai.probe.as_mut() {
        p.announce |= announce;
        return;
    }
    let result: Arc<Mutex<Option<std::result::Result<Hello, String>>>> = Arc::default();
    let out = result.clone();
    let probed = client.clone();
    let run = move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handshake(&*client)));
        *lock(&out) = Some(r.unwrap_or_else(|_| Err("internal error while contacting the AI helper".into())));
    };
    match std::thread::Builder::new().name("effectcraft-ai-probe".into()).spawn(run) {
        Ok(_) => s.ai.probe = Some(Probe { result, announce, client: probed }),
        Err(e) => s.ai.hello = Some(Err(format!("cannot contact the AI helper: {e}"))),
    }
}

fn handshake(c: &dyn SidecarClient) -> std::result::Result<Hello, String> {
    match c.hello() {
        Ok(h) => h.check().map(|_| h).map_err(|e| e.to_string()),
        Err(SidecarError::NotRunning { .. }) => Err(NOT_CONNECTED.into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Take a finished background handshake (call regularly while [`AiState::probe`] is set: the
/// desktop app does once per frame; [`Session::poll_jobs`] does too).
pub fn poll(s: &mut Session) {
    let Some(p) = &s.ai.probe else { return };
    let Some(r) = lock(&p.result).take() else { return };
    let announce = p.announce;
    let current = s.sidecar.as_ref().is_some_and(|c| same_client(c, &p.client));
    s.ai.probe = None;
    if !current {
        // answered for a client `ai.connect` has replaced: ask the current one instead
        refresh(s, announce);
        return;
    }
    if announce {
        let message = match &r {
            Ok(h) => format!("AI helper connected (version {})", h.version),
            Err(e) => format!("Connect AI Helper: {e}"),
        };
        s.events.push(crate::Event::Toast { message, error: r.is_err() });
    }
    s.ai.hello = Some(r);
}

#[cfg(not(target_arch = "wasm32"))]
fn tcp_client(port: u16, limits: Limits, token: Option<String>) -> Option<Arc<dyn SidecarClient>> {
    let client = effectcraft_sidecar::TcpClient::new(port, limits);
    Some(Arc::new(match token {
        Some(t) => client.with_token(t),
        None => client,
    }))
}

/// No sockets in a browser: the helper is never reachable there.
#[cfg(target_arch = "wasm32")]
fn tcp_client(_: u16, _: Limits, _: Option<String>) -> Option<Arc<dyn SidecarClient>> {
    None
}

fn status_json(s: &Session) -> Value {
    let (h, reason) = match &s.ai.hello {
        Some(Ok(h)) => (Some(h), None),
        Some(Err(e)) => (None, Some(e.clone())),
        None if s.ai.probe.is_some() => (None, Some("contacting the AI helper...".to_string())),
        None => (None, Some(NOT_CONNECTED.to_string())),
    };
    json!({
        "connected": h.is_some(),
        "probing": s.ai.probe.is_some(),
        "port": s.ai.port,
        "version": h.map(|h| h.version.clone()),
        "protocol": h.map(|h| h.protocol),
        "needProtocol": effectcraft_sidecar::PROTOCOL_VERSION,
        "features": h.map(|h| h.features.clone()).unwrap_or_default(),
        "featureStates": h.map(|h| json!(h.states)).unwrap_or_else(|| json!({})),
        // what this build can apply; a helper feature outside this list is not offered here
        "appliedKinds": APPLIED_KINDS,
        "reason": reason,
    })
}

fn status(s: &mut Session, _: &Value) -> Result<Value> {
    refresh(s, false);
    Ok(status_json(s))
}

fn connect(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(port) = p.get("port").filter(|v| !v.is_null()) {
        let port = port.as_u64().and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0);
        s.ai.port = port.ok_or_else(|| bad("ai.connect", "`port` must be 1…65535"))?;
    }
    // a new client and no capabilities until it answers; a probe still in flight is for the old
    // client, so its answer will be dropped ([`poll`])
    s.sidecar = None;
    s.ai.hello = None;
    refresh(s, true);
    match &s.ai.hello {
        Some(Err(e)) if s.ai.probe.is_none() => Err(EngineError::Other(e.clone())),
        _ => Ok(status_json(s)),
    }
}

// ---------- job folders ----------

/// The folder the `AI` job folders go in.
pub(crate) fn cache_root(s: &Session) -> PathBuf {
    s.ai.cache_root.clone().or_else(|| s.media_cache_folder()).unwrap_or_else(|| std::env::temp_dir().join("EffectCraft AI Cache"))
}

/// `dir` as a real folder (made when missing): never a symbolic link (or a Windows junction), so a
/// link planted in the cache cannot send the helper's writes elsewhere.
fn real_dir(dir: &Path) -> std::io::Result<()> {
    match std::fs::create_dir(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let m = std::fs::symlink_metadata(dir)?;
    if m.file_type().is_symlink() || !m.is_dir() {
        return Err(std::io::Error::other(format!("{} is not a plain folder (a link?)", dir.display())));
    }
    Ok(())
}

/// Make `<root>/AI/` (the root itself is the user's setting and may be anywhere; it is made with
/// its parents) as a plain folder, not a link. Returns it resolved.
fn open_ai_dir(root: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let ai = root.join("AI");
    real_dir(&ai)?;
    ai.canonicalize()
}

/// Make a new, empty job folder inside `ai_dir` named by `name()` (tried again with the next
/// name when one exists already, as a file, folder or link): `create_dir` makes it or fails, so a
/// folder is never shared with another job or another EffectCraft, and never follows a link.
pub(crate) fn create_job_dir(ai_dir: &Path, mut name: impl FnMut() -> String) -> std::io::Result<PathBuf> {
    let mut last = None;
    for _ in 0..JOB_DIR_TRIES {
        let dir = ai_dir.join(name());
        if dir.parent() != Some(ai_dir) {
            return Err(std::io::Error::other("a job folder name must be one plain name"));
        }
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no free job folder name")))
}

/// `<kind>-<milliseconds>-<process id>-<random>`: unique across instances (the folder itself is
/// made exclusively, [`create_job_dir`]).
fn job_dir_name(kind: &str) -> String {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ms = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(ms);
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    // no process ids in a browser (std's call would panic there)
    let pid = if cfg!(target_arch = "wasm32") { 0 } else { std::process::id() };
    format!("{kind}-{ms}-{pid}-{:016x}", h.finish())
}

/// A job folder this session made: removed (with whatever the helper wrote in it) when the job
/// ends, applied or not. A dropped, unapplied result (a cancel, a replaced project) removes it too.
pub(crate) struct JobDir(pub PathBuf);

impl Drop for JobDir {
    fn drop(&mut self) {
        // a plain folder this job made inside the checked cache; links in it are removed, never
        // followed
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------- jobs ----------

/// One step of applying a result: they all edit the same copy of the project ([`apply_atomic`]).
pub type Step = Box<dyn FnOnce(&mut Project, &mut EditorState) -> Result<()> + Send>;

/// Run `steps` as one undo step called `label`: all of them or none. Each step edits the same
/// copy of the project, so a failing step leaves the project, the undo history and the editor
/// state exactly as they were.
pub fn apply_atomic(s: &mut Session, label: &str, steps: Vec<Step>) -> Result<()> {
    s.edit(label, None, move |p, st| {
        for step in steps {
            step(p, st)?;
        }
        Ok(())
    })
}

/// What [`start_job`] runs on the job's thread once the helper's result files are checked: reads
/// them (in the job folder, still off the session's thread) and returns the apply steps' input.
pub type Reader = Box<dyn FnOnce(&[PathBuf], &Path) -> std::result::Result<Value, String> + Send>;

/// What [`start_job`] runs on the session's thread when the fingerprint still holds: the steps
/// that apply the result read by the [`Reader`].
pub type Applier = Box<dyn FnOnce(&Fingerprint, Value) -> Result<(Vec<Step>, Value)> + Send>;

/// What [`start_job`] runs on the job's thread before the helper is asked: writes the job's input
/// files into the (new, empty) job folder and returns their paths, which replace the target
/// layers' footage files as the request's `inputs`. It may stop early when the task is cancelled
/// (returning [`crate::render_queue::CANCELLED`]).
pub type Prepare = Box<dyn FnOnce(&Path, &crate::jobs::TaskCtl) -> std::result::Result<Vec<String>, String> + Send>;

/// One AI job ([`start_job`]).
pub struct JobSpec<'a> {
    pub kind: &'static str,
    pub label: &'a str,
    pub comp: ItemId,
    pub layers: &'a [LayerId],
    /// Sent to the helper.
    pub params: Value,
    pub read: Reader,
    pub apply: Applier,
    /// Makes the inputs on the job's thread (`None`: the target layers' footage files).
    pub prepare: Option<Prepare>,
}

/// Start a `kind` job on `layers` of `comp` (see the module docs). `wait` runs it to the end,
/// result applied, before returning (not in an [`AiState::background`] host).
pub fn start_job(s: &mut Session, spec: JobSpec, wait: bool) -> Result<Value> {
    let JobSpec { kind, label, comp, layers, params, read, apply, prepare } = spec;
    if !APPLIED_KINDS.contains(&kind) {
        return Err(EngineError::Other(format!("`{kind}` jobs are not supported by this build")));
    }
    helper_ready(s, kind).map_err(EngineError::Other)?;
    let client = s.sidecar.clone().ok_or_else(|| EngineError::Other(NOT_CONNECTED.into()))?;
    let wait = wait && !s.ai.background;
    let fingerprint = Fingerprint::capture(&s.project, comp, layers).ok_or(EngineError::NoComp)?;
    if fingerprint.layers.is_empty() {
        return Err(EngineError::Other("none of the layers is in the composition".into()));
    }
    let mut inputs: Vec<String> = Vec::new();
    for item in fingerprint.layers.iter().filter_map(|(_, i)| i.as_ref()) {
        if let effectcraft_project::ItemKind::Footage(f) = &item.kind
            && !f.path.is_empty()
            && !inputs.contains(&f.path)
        {
            inputs.push(f.path.clone());
        }
    }
    let root = cache_root(s);
    let fail = |e: std::io::Error| EngineError::Other(format!("AI cache {}: {e}", root.display()));
    let ai_dir = open_ai_dir(&root).map_err(fail)?;
    let dir = JobDir(create_job_dir(&ai_dir, || job_dir_name(kind)).map_err(fail)?);
    let mut req = JobRequest { kind: kind.into(), inputs, params, out_dir: dir.0.to_string_lossy().into() };
    let limits = s.ai.limits;
    let task_label = label.to_string();
    let work = move |ctl: &crate::jobs::TaskCtl| -> std::result::Result<Apply, String> {
        let dir = dir;
        if let Some(prepare) = prepare {
            req.inputs = prepare(&dir.0, ctl)?;
            if ctl.cancelled() {
                return Err(crate::render_queue::CANCELLED.to_string());
            }
        }
        let mut on_progress = |f: f64, st: &str| {
            ctl.progress((f.clamp(0.0, 1.0) * 1000.0) as u64, 1000);
            ctl.message(st.chars().take(200).collect::<String>());
        };
        let cancelled = || ctl.cancelled();
        let (_, files) = match effectcraft_sidecar::drive(&*client, &req, &limits, &cancelled, &mut on_progress) {
            Ok(r) => r,
            // the task system reports a cancelled task as cancelled, whatever the message
            Err(SidecarError::Cancelled) => return Err(crate::render_queue::CANCELLED.to_string()),
            Err(e) => return Err(e.to_string()),
        };
        ctl.message("Checking the result");
        let read = read(&files, &dir.0)?;
        let label = task_label;
        Ok(Box::new(move |s: &mut Session| {
            // the folder goes when this ends, applied or not
            let _dir = dir;
            fingerprint.check(&s.project).map_err(|why| EngineError::Other(format!("{why} while the AI job ran; nothing was changed")))?;
            let (steps, out) = apply(&fingerprint, read)?;
            apply_atomic(s, &label, steps).map_err(|e| EngineError::Other(format!("{e}; nothing was changed")))?;
            Ok(out)
        }))
    };
    s.spawn_task(task_kind(kind), label.to_string(), wait, work)
}

/// The task kind `jobs.list` shows for an AI job.
fn task_kind(kind: &str) -> &'static str {
    match kind {
        "echo" => "aiEcho",
        "transcribe" => "aiCaptions",
        _ => "ai",
    }
}

// ---------- echo (the protocol test kind) ----------

fn echo(s: &mut Session, p: &Value) -> Result<Value> {
    let (comp, layers) = layers_p(s, p)?;
    if layers.is_empty() {
        return Err(bad("ai.echo", "no `layers` given and no layer selected"));
    }
    let mut params = json!({});
    for k in ["steps", "failStep"] {
        if let Some(n) = p.get(k).and_then(Value::as_u64) {
            params[k] = json!(n.min(1000));
        }
    }
    let spec = JobSpec { kind: "echo", label: "AI Echo", comp, layers: &layers, params, read: Box::new(read_echo), apply: Box::new(apply_echo), prepare: None };
    start_job(s, spec, b_p(p, "wait").unwrap_or(false))
}

/// The echo result: `echo.json` (at most [`MAX_ECHO_BYTES`]), the request as the helper got it;
/// its `params` (`failStep`) and the file's name are what the apply steps use.
fn read_echo(files: &[PathBuf], dir: &Path) -> std::result::Result<Value, String> {
    use std::io::Read;
    let f = files.iter().find(|f| f.file_name().is_some_and(|n| n == "echo.json")).ok_or("the AI helper's echo result has no echo.json")?;
    let mut text = String::new();
    effectcraft_sidecar::open_result(f, dir, MAX_ECHO_BYTES)
        .map_err(|e| e.to_string())?
        .take(MAX_ECHO_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| format!("echo.json: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("echo.json is not JSON: {e}"))?;
    if v.get("kind").and_then(Value::as_str).is_some_and(|k| k != "echo") {
        return Err("echo.json is the result of another job kind".into());
    }
    Ok(json!({"file": "echo.json", "failStep": v.get("params").and_then(|p| p.get("failStep")).and_then(Value::as_u64)}))
}

/// Echo results, in two steps of one undo step: (1) a marker "AI Echo" at each target layer's in
/// point, (2) the result file's name as that marker's comment. `failStep: 2` fails step 2 (a test
/// of [`apply_atomic`]: the markers of step 1 are not kept either).
fn apply_echo(fp: &Fingerprint, read: Value) -> Result<(Vec<Step>, Value)> {
    let comp = fp.comp;
    let ids: Vec<LayerId> = fp.layers.iter().map(|(l, _)| l.id).collect();
    let file = read.get("file").and_then(Value::as_str).unwrap_or_default().to_string();
    let fail = read.get("failStep").and_then(Value::as_u64) == Some(2);
    let ids2 = ids.clone();
    let mark: Step = Box::new(move |p: &mut Project, _: &mut EditorState| {
        for id in &ids {
            let l = crate::commands::layer_mut(p, comp, *id)?;
            let t = l.layer_time(l.in_point);
            l.markers.push(Marker { time: t, comment: "AI Echo".into(), ..Default::default() });
            l.markers.sort_by_key(|m| m.time);
        }
        Ok(())
    });
    let note: Step = Box::new(move |p: &mut Project, _: &mut EditorState| {
        if fail {
            return Err(EngineError::Other("injected failure in step 2".into()));
        }
        for id in &ids2 {
            let l = crate::commands::layer_mut(p, comp, *id)?;
            if let Some(m) = l.markers.iter_mut().rev().find(|m| m.comment == "AI Echo") {
                m.comment = format!("AI Echo: {file}");
            }
        }
        Ok(())
    });
    let out = json!({"layers": fp.layers.iter().map(|(l, _)| l.id.0).collect::<Vec<_>>(), "file": read.get("file")});
    Ok((vec![mark, note], out))
}

pub mod captions;

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
