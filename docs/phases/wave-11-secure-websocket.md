# Wave 11 — `wss://` (TLS-wrapped WebSocket)

Decision record (architect-owned; user delegated the next
wave after Wave 10 shipped). The Group C proposal and the
Wave 10 design both deferred `wss://` as "a second wave":
it needs the `tlslib` session under a ws frame layer.
Nothing else was left unblocked (raw sockets stay
privilege/FFI-gated; the registry dissolved into Wave 9).

## Design

`wss` is `ws` with the transport swapped, nothing more.
`tlslib` upgrades a connected TCP fd in place (same int
handle), and `tls_send_all` / `tls_recv` mirror the net
versions exactly — so the whole ws module ports by
replacing the four transport calls. The framing codec
(`ws_encode_frame`, `ws_decode_frame`, `ws_mask`,
`ws_expected_accept`) is transport-agnostic and shared
unchanged; only byte movement is transport-specific.

Explicit `wss_*` mirror functions (not transport
injection): `wss_connect(host, port, path, ca_pem)`,
`wss_send_text`, `wss_send_bytes`, `wss_recv`,
`wss_send_close`, `ws_close`-analog `wss_close`,
`wss_accept(listener, cert_pem, key_pem)`,
`wss_server_recv`, plus internal byte-exact readers
(`ws_read_exact` is hardcoded to `net_recv`; the wss
path needs the tls variant). This duplicates ~60 lines
of transport glue — consistent with the codebase's
mirror-everything discipline, and it keeps every call
site reading plainly. No new runtime ops, no new
builtins, no FFI changes, no spec change.

Trust model inherits `tlslib`'s one-way loopback TLS:
client verifies the server chain against the given CA
PEM, no hostname check, no client certs, no ALPN —
same documented limits. `ws://` is untouched.

Out of scope (same as ws v1, unchanged): fragmentation
reassembly, compression, subprotocols, `ws_shut`-style
half-close is included (`wss_send_close`), masked-server
strictness and unmasked-server strictness both enforced
(the same shared frame loop semantics over TLS).

## Acceptance

- stdlib codec tests already cover framing (shared);
  new coverage is transport-level, all live-loopback:
- `tests/corpus/project/proj29_wss/` (toto↔toto over
  TLS, checked-in test certs copied as fixtures):
  text + binary echo, ping/pong, close handshake,
  masked-server rejection — the proj28 script over
  `wss_*`, same determinism contract, new goldens.
- Python interop extended both directions
  (`ws_ref.py` gains `--tls` + cert args reusing the
  same PEMs; new ports): toto client vs Python TLS
  server, Python TLS client vs toto server. Same
  skip-without-python3 rule.
- No `check.sh` changes (same reasoning as Wave 10:
  existing gates cover it).
- Full gate green + CI green (recorded below on push).

## Non-goals

- No ALPN/hostname/client-cert changes to `tlslib`
  (its Wave 2 contract stands).
- No `ws://` behavior change; no new runtime code.

## As built + verification (2026-11-30)

As designed: no Rust changes (`git status` shows only
`stdlib/ws.gzv`, `crates/toto-cli/tests/{ws.rs,
ws_ref.py}`, this doc, and the new fixture). The `wss_*`
family in `stdlib/ws.gzv` reuses the shared codec
(`ws_encode_frame`, `ws_decode_frame`, `ws_mask`,
`ws_expected_accept`) and mirrors the `ws_*` transport
glue over `tls_*` calls: `wss_connect`, `wss_accept`,
`wss_send_text`, `wss_send_bytes`, `wss_recv`,
`wss_server_recv`, `wss_send_close`, `wss_close`,
`wss_send_raw`, plus private `wss_shut`,
`wss_read_exact`, `wss_read_headers`, `wss_send_frame`,
`wss_next_frame` (same ping-auto-reply / pong-consumed /
masked-server-rejection semantics as the `ws` loop).

Local gate, all green: `cargo fmt --check` clean;
workspace clippy (all targets) clean; `cargo test -p
toto-cli --test ws` 4/4 (both directions over `ws://`
and `wss://` against the independent `ws_ref.py`
oracle, now with `--tls` server/client modes on ports
48633/48634); `proj29_wss` loopback deterministic 3/3
(`WSS-CLIENT-OK`, `WSS-MASKED-REJECTED`) with goldens;
full corpus suite pass; stdlib `toto test` 27/27
(includes `test_ws.gzv`).

CI: run 46395667475 (head d7f3f9b) — Success:
check + release-gates + bench + macOS/Linux ARM64 probes
green, Windows probe informational under
continue-on-error. Two findings on the way: run
46392186612 (head 6cc67de) failed check on clippy
`-D warnings` (`unused_mut` in the new wss interop test —
fixed in d7f3f9b), and the rerun then failed on the known
`drain_under_load_then_exit_clean` flake (flag-file timing,
unrelated to this wave; reran green per standing
practice).
