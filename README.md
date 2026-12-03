# Toto (.gzv) — a concurrent systems language in Rust

Toto is a small, statically-typed language for concurrent networked
services: green threads with channels and `select`, `Result`/`Option`
errors with `?`, a frozen standard library, and one toolchain
(`toto run/test/build/lint/coverage/doc/lsp`) from source to
self-contained distribution. Programs are `.gzv` files.

Status: the v2.5 roadmap is fully shipped on `main` — Enterprise
Waves 0–5 and language Waves 6–11, every gate green in CI. The
only things ever left out were declined or blocked by design
(see [open proposals](#where-things-are-decided)).

---

## Part 1 — Using Toto

### Install and run your first program

You need a stable Rust toolchain ([rustup](https://rustup.rs)).

```sh
git clone https://github.com/iamstoick/toto.git && cd toto
cargo build -p toto-cli
./target/debug/toto run examples/01_hello.gzv
```

Expected output:

```text
hello, toto
hello, world
42
3.14159
true
```

No project setup is needed to run a file: `toto run` works on any
`.gzv`, and `gzv.std/...` imports resolve to the frozen standard
library automatically.

### Learn the language in order

The [`examples/`](examples/) programs are the tutorial — each is a
complete runnable file with exact, deterministic output. Read and
run them in this order:

1. **Basics** — `01_hello` (values, variables, printing),
   `02_functions` (recursion, closures), `03_results`
   (`Result`/`Option`, `?`, explicit checks), `04_structs`,
   `05_arrays`, `06_strings`.
2. **Real programs** — `07_files` (read/write files),
   `08_json`, `09_concurrency` (`spawn`, channels, `select`),
   `11_crypto` (SHA-256 against a published vector).
3. **Networked services** — `10_http` (router + server + client
   in one program), `12_websocket` (echo + close handshake).

```sh
./target/debug/toto run examples/09_concurrency.gzv
```

Two rules explain most of the language:

- `main` always has the shape `fn main() -> int`. Fallible work
  moves into a `run() -> Result<_, _>` helper that uses `?`;
  `main` prints the result and returns `0` or `1`. Every example
  from `08` on follows this pattern — copy it.
- Concurrency is deterministic with the default `--workers 1`:
  same program, same output, every run. Higher values enable
  M:N work-stealing with nondeterministic interleavings.

### Start your own project

```sh
./target/debug/toto init myapp
cd myapp
```

This creates `toto.toml` (name, version, entry point),
`main.gzv` (prints a greeting), and `tests/example.gzv`.
The layout convention is:

- `main.gzv` — the entry point (`fn main() -> int`).
- `lib/*.gzv` — your modules, via `import "lib/name.gzv";`.
- `tests/*.gzv` — one program per file; `toto test` runs each
  and counts exit `0` as a pass.

Then look at [`apps/wordfreq/`](apps/wordfreq/) — a concurrent
word-count service whose project tests pass and whose built
executable matches the interpreter byte for byte.

### Toolchain reference

| Command | Purpose |
| ------- | ------- |
| `toto run [--workers N] <file.gzv>` | run any program, no setup needed |
| `toto dev [--workers N] [--drain-timeout SECS] <file.gzv>` | rebuild and restart on every save |
| `toto test` | run the project tests (`tests/*.gzv`, exit 0 = pass) |
| `toto fmt [--check] <file.gzv>...` | format files in place |
| `toto lint [--deny-warnings] <file.gzv>...` | hygiene lints (E05xx warnings) |
| `toto coverage [--fail-under PCT] <file.gzv>...` | LCOV report on stdout |
| `toto doc [--out DIR] <file.gzv>...` | API docs as Markdown |
| `toto build [--release] [--offline]` | build the project executable |
| `toto dist [--release] [--offline]` | self-contained `target/dist/<name>/` layout |
| `toto lsp` | language server on stdio (hover, go-to-definition, diagnostics) |
| `toto init <name>` | scaffold a project |
| `toto add/update/publish/release` | versioned git dependencies (`toto.toml` + `toto.lock`) |
| `toto index add/remove/list` | curate `./toto-index.toml` (bare-name registry) |

### Standard library

Thirty-three frozen modules under [`stdlib/`](stdlib/), imported
as `gzv.std/<name>.gzv`:

- **Services** — `http` (routing, middleware, client), `ws`
  (`ws://` and `wss://`), `tls`, `net`, `proto`.
- **Data** — `json`, `toml`, `yaml`, `config`, `bytes`,
  `collections`, `strings`, `math`, `time`, `compress`.
- **Enterprise** — `db` (Postgres/MySQL/SQLite + pooling +
  migrations), `oidc`, `jwt`, `password`, `saml`, `ldap`,
  `secrets`, `log`, `metrics`, `trace`, `context`.
- **System** — `io`, `fs`, `ffi`, `ffi_thread`, `crypto`,
  `migrate`, `smoke`.

### Performance

Two CPU-bound workloads, identical algorithms in each language,
best of 3 runs on one Apple-silicon machine:

| Workload | Rust | Go | Node.js | Python | Toto |
| -------- | ---- | -- | ------- | ------ | ---- |
| fib(35), recursive | 0.028s | 0.031s | 0.126s | 0.626s | 101.5s |
| sum 0..50M, loop | 0.003s | 0.018s | 0.330s | 2.9s | 64.1s |

Read the ratio, not the absolutes: Rust and Go tie at the
top, Node.js trails by ~5–110×, Python by ~20–1000×, and
Toto's interpreter trails Python by another ~20–160×.
The caveat matters — Toto ran here as a debug
tree-walking interpreter (`toto run`), while Rust and Go
ran as optimized native binaries. Toto's performance
story is the Cranelift JIT and AOT paths, not the
interpreter; treat this table as the baseline they have
to beat.

---

## Part 2 — Contributing to Toto

### Layout

- `crates/toto-runtime/` — production runtime (GC heap,
  scheduler, channels/select/scopes, MIR executor).
- `crates/toto-compiler/` — lexer, parser, checker, HIR/MIR,
  interpreters, `tlslib`/`netsys`/`db` native modules.
- `crates/toto-cli/` — the `toto` binary and integration tests.
- `crates/toto-jit/` — Cranelift backend and `toto dev` driver.
- `stdlib/` — frozen standard library (`.gzv` + `tests/`).
- `examples/` — user-facing tutorial programs (see Part 1).
- `tests/corpus/` — golden transcript suite: every `.gzv`
  pins stdout/stderr/exit code.
- `apps/wordfreq/` — sample service. `bench/` — benchmarks.
- `docs/` — decisions (`decisions/`, D1–D8), phase reports
  (`phases/`), policies. `spikes/` — throwaway prototypes.

### The gate (run before pushing)

```sh
./scripts/check.sh
```

This is exactly what CI runs on Linux x86_64
([ci.yml](.github/workflows/ci.yml)): `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`
(the config, not a default — run that exact line),
`cargo test --workspace`, the stdlib suite, Tier-A/B lint
over the repo's own programs, coverage and registry gates,
the `toto doc` surface check, and the wordfreq
interpreter-vs-built proof. macOS and Linux ARM64 probes
run alongside; Windows is informational only.

### Conventions that will save you a round trip

- **Determinism first.** Concurrent tests must print the same
  bytes on every run under `--workers 1`: order every
  observable event through blocking send/recv pairs, never
  print ports/fds/timing, and use fixed loopback ports from
  your area's range (see the port comment in
  `crates/toto-cli/tests/ws.rs`). A test that cannot be
  made deterministic does not land.
- **Goldens pin everything.** Adding a corpus case means
  `main.gzv` plus exact `main.stdout` / `main.stderr` /
  `main.status` siblings; error cases pin the diagnostic
  text too.
- **Stdlib is embedded.** `stdlib/*.gzv` ships inside the
  binary via `include_str!` — rebuild with `cargo build`
  after editing it, or `toto lint` will check the stale copy.
- **No new registries or runtimes by accident.** The
  package index is deliberately a curated file plus git
  tags (Waves 7/9); proposals live in `docs/phases/`
  before code does.
- **Docs carry their proof.** Phase reports record the CI
  run id against its head commit hash, never against
  "HEAD", including failures met on the way.

### Where things are decided

- API and behavior decisions: [docs/decisions/](docs/decisions/)
  (D1–D8, ratified).
- Shipped work: [docs/phases/](docs/phases/) — Enterprise
  Waves 0–5 (foundations, networking, services, data,
  operations, tooling) and language Waves 6–11 (bytes,
  registry index, concurrent coverage, release, `ws://`,
  `wss://`).
- Open proposals, explicitly unscheduled:
  [raw sockets](docs/phases/group-c-raw-sockets-proposal.md)
  (packet capture needs a capability/privilege story plus
  deferred FFI work). The
  [WebSocket proposal](docs/phases/group-c-websocket-proposal.md)
  is done — it became Waves 10–11.

---

## Policies and license

- [Stability](docs/stability.md), [Deprecation](docs/deprecation.md),
  [Support](docs/support.md) (N−1 minors, 12 months),
  [Security](SECURITY.md), [GC](docs/gc.md),
  [Releases](docs/release.md) (attestations, SBOM, reproducibility).

Dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).
