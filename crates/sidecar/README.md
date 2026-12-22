# effectcraft-sidecar

Client for the optional local AI helper: the `craft-ai` Python process in craft-suite
(`sidecar/`). EffectCraft never bundles or starts it. The engine uses this crate only when it is
built with its `sidecar` feature (`ai.status`, `ai.connect`, `ai.echo`; see
`crates/engine/src/ai.rs`); without the feature nothing depends on it.

- `SidecarClient`: hello, start, status, cancel. `TcpClient` talks to the helper on `127.0.0.1`
  only (one JSON line per request, one reply line, one deadline for the whole exchange) and sends
  the helper's per-launch token from `token_file()`; the engine's tests install a scripted fake.
- `drive`: runs one job to the end with progress, cancel, a wall-clock timeout and a limit on
  failed polls (a killed helper fails the job).
- `check_result`: result files must be regular files (not links) inside the job's folder, within
  the count and size caps of `Limits`; `open_result` checks again on the open handle.
- `fake` (feature `fake`): an in-process loopback helper whose `Script` produces malformed replies,
  version mismatches, missing, oversized or escaping result files, failures, a helper that dies
  mid-job, a silent or trickling peer and a required token.

Socket code is native only; the protocol types and `drive` build for wasm32 too (`cargo xtask
wasm`). No async runtime: `std::net` only.

## Origin and follow-up

This crate is a copy of FilmCraft's `filmcraft-sidecar` (the same protocol version, limits and
tests; FilmCraft's helper client is our own code under the same licence). AGENTS.md rule 9 says
shared protocol clients belong in storytold/craft-libs. Follow-up: move this client into a
craft-libs crate in its own pull request (keeping behaviour, limits and tests), then point both
EffectCraft and FilmCraft at it with a `rev` move, and delete this copy. Until then, keep it in
step with FilmCraft's copy and with `craft_ai/protocol.py`.
