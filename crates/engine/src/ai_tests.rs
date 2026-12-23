//! The AI helper connection and its job pattern, against the scripted helper of
//! `effectcraft-sidecar` (feature `fake`): a real loopback server (native only).

#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use effectcraft_project::LayerId;
use effectcraft_sidecar::fake::{FakeHelper, ResultMode, Script};
use serde_json::{Value, json};

use super::*;

fn limits() -> Limits {
    Limits { poll_interval: Duration::from_millis(5), max_poll_failures: 3, io_timeout: Duration::from_secs(2), ..Default::default() }
}

/// A folder of this test's own for the job folders.
fn cache(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("effectcraft-ai-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// A comp with one solid layer, connected to `h` (when given), the job folders in `cache(name)`.
fn session(h: Option<&FakeHelper>, name: &str) -> (Session, u64) {
    let mut s = Session::default();
    s.execute_checked("comp.new", json!({"width": 64, "height": 64, "frameRate": 30, "duration": 4})).unwrap();
    let layer = s.execute_checked("layer.newSolid", json!({"name": "Box", "color": "#fff"})).unwrap()["layer"].as_u64().unwrap();
    s.ai.limits = limits();
    s.ai.cache_root = Some(cache(name));
    s.ai.token = Some("test-token".into());
    if let Some(h) = h {
        s.execute("ai.connect", json!({"port": h.port()})).unwrap();
    }
    (s, layer)
}

fn markers(s: &Session, layer: u64) -> Vec<String> {
    s.active_comp().unwrap().layer(LayerId(layer)).unwrap().markers.iter().map(|m| m.comment.clone()).collect()
}

/// Job folders left in the session's AI cache (the fake's `Outside` result writes a file next to
/// them, which is not one).
fn job_dirs(s: &Session) -> usize {
    std::fs::read_dir(cache_root(s).join("AI")).map(|rd| rd.flatten().filter(|e| e.path().is_dir()).count()).unwrap_or(0)
}

fn last_job(s: &Session) -> crate::jobs::JobRecord {
    s.job_log.last().cloned().unwrap()
}

/// Wait until every task's work has returned, without applying anything.
fn until_worked(s: &Session) {
    let t0 = Instant::now();
    while s.jobs().iter().any(|j| j.running) {
        assert!(t0.elapsed() < Duration::from_secs(20), "the job never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn without_a_helper_the_echo_job_is_disabled_with_the_reason() {
    // a port nobody listens on: bind one, then free it
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let (mut s, layer) = session(None, "none");
    let e = s.execute("ai.connect", json!({"port": port})).unwrap_err().to_string();
    assert!(e.contains("craft-ai"), "{e}");
    let st = s.execute("ai.status", json!({})).unwrap();
    assert_eq!(st["connected"], false);
    assert!(st["reason"].as_str().unwrap().contains("not running"), "{st}");
    let e = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string();
    assert!(e.contains("not running"), "{e}");
    assert!(markers(&s, layer).is_empty());
}

#[test]
fn a_helper_of_another_protocol_or_without_the_feature_is_refused() {
    let h = FakeHelper::start(Script { protocol: 99, version: "9.9".into(), ..Default::default() }).unwrap();
    let (mut s, layer) = session(None, "version");
    let e = s.execute("ai.connect", json!({"port": h.port()})).unwrap_err().to_string();
    assert!(e.contains("version 9.9"), "{e}");
    assert!(s.execute("ai.echo", json!({"layers": [layer], "wait": true})).is_err());

    let h = FakeHelper::start(Script { features: vec!["reframe".into()], ..Default::default() }).unwrap();
    let st = s.execute("ai.connect", json!({"port": h.port()})).unwrap();
    assert_eq!(st["connected"], true);
    let e = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string();
    assert!(e.contains("does not provide `echo`"), "{e}");
    assert!(h.started().is_empty(), "the helper was not asked");
    // a kind this build cannot apply is refused before the helper is asked, even when offered
    let comp = s.active_comp_id().unwrap();
    let spec = JobSpec {
        kind: "reframe",
        label: "Reframe",
        comp,
        layers: &[LayerId(layer)],
        params: json!({}),
        read: Box::new(read_echo),
        apply: Box::new(apply_echo),
        prepare: None,
    };
    assert!(start_job(&mut s, spec, true).unwrap_err().to_string().contains("not supported"));
    assert!(h.started().is_empty());
}

#[test]
fn the_token_goes_with_every_request() {
    let h = FakeHelper::start(Script { token: Some("test-token".into()), ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "token");
    s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap();
    assert_eq!(markers(&s, layer), ["AI Echo: echo.json"]);
    s.ai.token = Some("wrong".into());
    let e = s.execute("ai.connect", json!({"port": h.port()})).unwrap_err().to_string();
    assert!(e.contains("unauthorized"), "{e}");
}

#[test]
fn an_echo_job_applies_as_one_undo_step_and_leaves_no_folder() {
    let h = FakeHelper::start(Script::default()).unwrap();
    let (mut s, layer) = session(Some(&h), "ok");
    let steps = s.history.undo.len();
    let r = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap();
    assert_eq!(r["layers"], json!([layer]));
    // both apply steps landed, in one undo step
    assert_eq!(markers(&s, layer), ["AI Echo: echo.json"]);
    assert_eq!(s.history.undo.len(), steps + 1);
    assert_eq!(last_job(&s).status, "done");
    assert_eq!(job_dirs(&s), 0, "the job folder is removed once the result is applied");
    let sent = h.started();
    assert_eq!(sent.len(), 1);
    assert!(PathBuf::from(&sent[0].out_dir).starts_with(cache_root(&s).canonicalize().unwrap()), "the helper writes in the session's AI cache");
    assert!(s.undo());
    assert!(markers(&s, layer).is_empty(), "one undo takes the whole result back");
}

#[test]
fn a_failing_apply_step_changes_nothing() {
    let h = FakeHelper::start(Script::default()).unwrap();
    let (mut s, layer) = session(Some(&h), "atomic");
    let (before, steps) = (s.project.clone(), s.history.undo.len());
    let e = s.execute("ai.echo", json!({"layers": [layer], "failStep": 2, "wait": true})).unwrap_err().to_string();
    assert!(e.contains("injected failure") && e.contains("nothing was changed"), "{e}");
    // step 1's markers went with step 2
    assert!(Arc::ptr_eq(&s.project, &before));
    assert_eq!(s.history.undo.len(), steps);
    assert_eq!(last_job(&s).status, "failed");
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn a_layer_changed_while_the_job_ran_gets_no_result() {
    let h = FakeHelper::start(Script { steps: 40, ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "stale");
    s.execute("ai.echo", json!({"layers": [layer]})).unwrap();
    s.execute_checked("layer.rename", json!({"layer": layer, "name": "Renamed"})).unwrap();
    let edited = s.project.clone();
    s.wait_jobs();
    let job = last_job(&s);
    assert_eq!(job.status, "failed");
    assert!(job.message.contains("changed while the AI job ran"), "{}", job.message);
    assert!(Arc::ptr_eq(&s.project, &edited), "the result was not applied");
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn a_cancel_wins_over_a_ready_result_and_reaches_a_running_job() {
    // the result is ready (the work returned) but not applied yet: the cancel still wins
    let h = FakeHelper::start(Script { steps: 0, ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "cancel-ready");
    let job = s.execute("ai.echo", json!({"layers": [layer]})).unwrap()["job"].as_str().unwrap().to_string();
    until_worked(&s);
    let before = s.project.clone();
    assert!(s.cancel_job(&job));
    s.wait_jobs();
    assert_eq!(last_job(&s).status, "cancelled");
    assert!(Arc::ptr_eq(&s.project, &before));
    assert_eq!(job_dirs(&s), 0, "an unapplied result's folder is removed too");

    // a job still running: the helper is told to stop
    let h = FakeHelper::start(Script { steps: 100_000, ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "cancel-running");
    let job = s.execute("ai.echo", json!({"layers": [layer]})).unwrap()["job"].as_str().unwrap().to_string();
    let t0 = Instant::now();
    while h.started().is_empty() {
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(s.cancel_job(&job));
    s.wait_jobs();
    assert_eq!(last_job(&s).status, "cancelled");
    assert_eq!(h.cancelled().len(), 1);
    assert!(markers(&s, layer).is_empty());
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn a_replaced_project_gets_no_result() {
    let h = FakeHelper::start(Script { steps: 40, ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "replaced");
    s.execute("ai.echo", json!({"layers": [layer]})).unwrap();
    s.replace_project(effectcraft_project::Project::default(), None);
    s.wait_jobs();
    assert!(s.tasks.is_empty());
    assert!(s.project.comps().next().is_none(), "nothing was applied to the new project");
    assert_eq!(job_dirs(&s), 0);
}

#[test]
fn hostile_results_are_refused() {
    for (mode, why) in [
        (ResultMode::Outside, "outside"),
        (ResultMode::Missing, "missing"),
        (ResultMode::Files { files: vec![("echo.json".into(), b"{not json".to_vec())], meta: Value::Null }, "not JSON"),
        (ResultMode::Files { files: vec![("other.bin".into(), b"x".to_vec())], meta: Value::Null }, "no echo.json"),
        (ResultMode::Fail("no GPU".into()), "no GPU"),
    ] {
        let h = FakeHelper::start(Script { result: mode.clone(), ..Default::default() }).unwrap();
        let (mut s, layer) = session(Some(&h), "hostile");
        let before = s.project.clone();
        let e = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string();
        assert!(e.contains(why), "{mode:?}: {e}");
        assert!(Arc::ptr_eq(&s.project, &before), "{mode:?}");
        assert_eq!(job_dirs(&s), 0, "{mode:?}");
    }
    // an oversized echo.json itself is refused on the open file
    let big = vec![b' '; MAX_ECHO_BYTES as usize + 1];
    let h =
        FakeHelper::start(Script { result: ResultMode::Files { files: vec![("echo.json".into(), big)], meta: Value::Null }, ..Default::default() }).unwrap();
    let (mut s, layer) = session(Some(&h), "hostile-big");
    let e = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string();
    assert!(e.contains("at most"), "{e}");
}

#[test]
fn a_background_host_never_waits_on_the_helper() {
    let h = FakeHelper::start(Script { hello_delay: Duration::from_millis(300), ..Default::default() }).unwrap();
    let (mut s, layer) = session(None, "background");
    s.ai.background = true;
    let t0 = Instant::now();
    let st = s.execute("ai.connect", json!({"port": h.port()})).unwrap();
    assert!(t0.elapsed() < Duration::from_millis(250), "connect waited for the helper");
    assert_eq!(st["probing"], true);
    assert!(s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string().contains("contacting"));
    while s.ai.probe.is_some() {
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
        s.poll_jobs();
    }
    assert!(s.events.iter().any(|e| matches!(e, crate::Event::Toast { message, error: false } if message.contains("connected"))));
    // `wait` is ignored: the job runs in the background and lands on a later poll
    let r = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap();
    assert!(r["job"].is_string(), "{r}");
    s.wait_jobs();
    assert_eq!(markers(&s, layer), ["AI Echo: echo.json"]);
}

#[test]
fn a_planted_link_in_the_cache_is_refused() {
    #[cfg(unix)]
    {
        let h = FakeHelper::start(Script::default()).unwrap();
        let (mut s, layer) = session(Some(&h), "link");
        let root = cache_root(&s);
        let elsewhere = cache("link-target");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, root.join("AI")).unwrap();
        let e = s.execute("ai.echo", json!({"layers": [layer], "wait": true})).unwrap_err().to_string();
        assert!(e.contains("not a plain folder"), "{e}");
        assert!(h.started().is_empty());
    }
}
