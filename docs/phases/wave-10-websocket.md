# Wave 10 — WebSocket client (`ws://`) (DESIGN)

Decision record (architect-owned on explicit user delegation
to build the next wave; the Group C WebSocket proposal
recorded feasibility with two gaps — this wave closes both
and ships the client).

## What ships

- Runtime: `toto_rt_crypto_sha1` (one-shot SHA-1 through
  the already-linked system libcrypto — same discipline
  as the other 14 digest ops) + `toto_rt_ws_mask`
  (payload XOR with a 4-byte key; loud error on any
  other key length; no new error slot — the stdlib
  wrapper validates, the extern defensively refuses).
  Wired in all four places each needs (LINKED,
  POSIX_ONLY, interpreter dispatch, executor dispatch),
  following the exact `sha256` shape.
- `gzv.std/crypto`: `crypto_sha1` wrapper.
- `gzv.std/ws`: `ws_connect(host, port, path)`,
  `ws_send_text`, `ws_send_bytes`, `ws_recv` (one frame;
  ping auto-pong, close surfaces as a message),
  `ws_close`, plus `ws_accept` (server side: validate
  Upgrade, send 101 — the peer half for tests and local
  tooling, not a framework).
- Rules: client frames always masked (fresh
  `crypto_random(4)` key per frame — RFC 6455 §5.3);
  masked server frames are a loud error (servers MUST
  NOT mask); fragmentation (opcode 0) is a loud error;
  all three length classes supported both ways; close
  handshake is user-driven (`recv` → close message →
  `ws_close`); no `wss://`, no compression, no
  subprotocols (documented).

## What does NOT ship (documented limits, not gaps)

- `wss://` (needs the `tlslib` session under ws framing —
  its own wave), servers beyond `accept`, fragmentation
  reassembly, per-message compression, subprotocol
  negotiation. Each refusal is loud with a fixed string.

## Verification (mirrors the HTTP interop shape)

- RFC vectors pinned byte-for-byte in toto (no network):
  the §1.3 handshake accept
  (`dGhlIHNhbXBsZSBub25jZQ==` →
  `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`) and the §5.7 masked
  "Hello" frame, in `stdlib/tests/test_ws.gzv` (runs in
  the stdlib `toto test` gate) plus mask round-trips and
  every loud refusal.
- Toto↔toto single-program round trip (listener +
  `go` client, echo, deterministic): text, binary,
  ping/pong, close handshake — plus a misbehaving-peer
  case asserting the strict client rejects a masked
  server frame. Lives in
  `tests/corpus/project/proj28_ws/` with goldens.
- Python-stdlib reference interop (independent oracle,
  zero new deps): toto client vs Python server, Python
  client vs toto server (`crates/toto-cli/tests/ws.rs`
  + `ws_ref.py`, ports 48623-48624), gated on
  `python3` presence like the `git_available` pattern.
- No `check.sh` changes needed: codec vectors run in
  the existing stdlib `toto test` gate step; the
  loopback round trip and both interop directions run
  in `cargo test --workspace` (part of the `check`
  step); all offline except the Python interop, which
  skips cleanly without python3.
- Full gate green + CI green (recorded below on push).

## As-built corrections (found by verification)

- OpenSSL one-time init on coroutine stacks (real
  runtime bug, macOS SIGBUS): any program importing
  `gzv.std/http.gzv` transitively (it contains `go`
  blocks) runs on the runtime executor, where the first
  EVP call ran `OPENSSL_init_crypto`'s self-discovery
  `dlopen` on a 64 KiB task stack — dyld stack growth
  the macOS guard turns into SIGBUS (Linux merely gets
  lucky). Fix: `cryptolib::ensure_init()` on the
  creating thread in `Scheduler::new` (all scheduler
  sites are big-stack threads), best-effort; per-call
  error slots unchanged. The new corpus round trip is
  the regression test (it dead-crashes without the
  fix on macOS ARM).
- Handshake over-read (real protocol bug): the header
  reader's chunked `recv` swallowed bytes past
  `\r\n\r\n` when a peer pipelined 101+first-frame
  together, silently dropping the frame. Fix:
  byte-at-a-time headers (handshakes are once per
  connection); frame reads were already exact by
  construction. Caught by the masked-server interop
  case (50/50 flake before the fix, 6/6 deterministic
  after).
- `ws_next_frame` is shared by `ws_recv` (client:
  masked server frames are loud) and the new
  `ws_server_recv` (server: unmasked client frames are
  loud); ping auto-replies in both directions with the
  correct masking. Unsolicited and solicited pongs alike
  are consumed, never surfaced — liveness is proven by
  the conversation continuing, and the close handshake
  is explicit (`ws_close` / `ws_send_close` +
  `ws_recv`).
- `ws_send_close` (half-close) added for deterministic
  goodbyes where the tester needs the peer's answer;
  `ws_close` is built on it.
- Full gate green + CI green (recorded below on push).

## CI record

- Run 46343287033 (head `a109bd2`, the Wave 10 commit):
  `check` failed in 2 minutes — clippy `ptr_arg`
  (`&PathBuf` in the new `ws.rs` test helper) under the
  `-D warnings` gate. Local `cargo clippy` runs had
  scoped to the lib and never compiled the new test
  target with deny on; diagnosis straight from the gate
  log (exact lint + suggested fix); no product code
  touched.
- Fix commit (one-line signature `&PathBuf` ->
  `&Path`, interop suite green locally); rerun outcome
  recorded here on completion.
- That rerun's `check` failed on `stdlib_table_is_complete`
  (32 vs pinned 31): adding `gzv.std/ws` to the MODULES
  table tripped the count pin — same shape as Wave 6's
  bytes addition. The pin lives in `tests/project.rs`,
  a target my local runs had skipped; full non-network
  compiler suite is green after bumping to 32. Lesson
  recorded: run the whole suite, not the touched subset.
- Run 46349962394 (head `af9b5c6`, the pin bump):
  SUCCESS — check + release-gates + bench +
  macOS/Linux-ARM probes green; Windows probe the known
  informational failure. The final tree is now
  CI-confirmed green on this run.
- Run 46355259761 (head `ffbffe5`, the CI-record commit):
  `check` failed in `drain_under_load_then_exit_clean`
  (the drain flag file never appeared within its 10 s
  window — a SIGTERM/drain timing test with sleeps and
  rendezvous windows). No plausible mechanism links it
  to this diff (scheduler init adds microseconds of
  CPU, no I/O, no locks; the test exercises HTTP
  serving, signals, and file flags, none of which this
  wave touches); it passes locally (2/2 in 5.69 s).
  The abort came early enough that later test targets
  (including the new `ws` interop suite and the rest
  of `corpus`) never started — 19 suites green, drain
  the lone failure. Diagnosed as CI-load flake per the
  Wave 4 precedent; reran the failed `check` job, which
  went SUCCESS in full (including the ws interop
  suites and the complete corpus). Final tree
  CI-confirmed green.
