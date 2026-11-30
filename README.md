# Toto (.gzv) — a concurrent systems language in Rust

Toto is a small, statically-typed language for concurrent networked
services: green threads with channels and `select`, `Result`/`Option`
errors with `?`, a frozen standard library, and one toolchain
(`toto run/test/build/lint/coverage/doc/lsp`) from source to
self-contained distribution. Programs are `.gzv` files.

Status: the v2.5 roadmap is fully shipped on `main` — Enterprise
Waves 0–5, Waves 6–11, every gate green in CI. The only things ever
left out were declined or blocked by design (see
[Not in scope](#not-in-scope)).

## Quickstart

Prerequisites: latest stable Rust.

```sh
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

A function with an error path, called from `main`:

```toto
fn parse_port(s: string) -> Result<int, string> {
    if s == "http" {
        return Ok(80);
    }
    return Err("unknown service: " + s);
}

fn main() -> int {
    println(parse_port("http"));
    return 0;
}
```

Concurrency is green threads plus channels; `main` stays `-> int`
and fallible work moves into `run() -> Result<_, _>` with `?`:

```toto
fn main() -> int {
    let ch = chan<int>();
    go {
        let v = <-ch;
        ch <- v + 1
    }
    ch <- 41;
    println(<-ch);   // 42
    return 0;
}
```

Scheduling is deterministic with the default `--workers 1`; higher
values enable M:N work-stealing with nondeterministic interleavings.

## Examples

Twelve runnable programs under [`examples/`](examples/), each with
exact output verified on every run (networked ones use loopback with
fixed ports). Run any of them with `toto run examples/<file>`:

| File | Covers |
| ---- | ------ |
| `01_hello.gzv` | `println`, variables, `int`/`float`/`bool`/`string` |
| `02_functions.gzv` | recursion, first-class functions, closures |
| `03_results.gzv` | `Result`/`Option`, `?`, explicit `Ok` checks |
| `04_structs.gzv` | structs, nesting, arrays of structs |
| `05_arrays.gzv` | arrays, ranges, `sort`/`filter`/`fold` via `collections` |
| `06_strings.gzv` | `strings` stdlib plus string builtins |
| `07_files.gzv` | file read/write, line splitting via `io` |
| `08_json.gzv` | build, stringify, parse, field access |
| `09_concurrency.gzv` | `go`, channels, fan-out, `select` |
| `10_http.gzv` | HTTP router + server and client in one program |
| `11_crypto.gzv` | SHA-256 against the NIST `"abc"` vector |
| `12_websocket.gzv` | WebSocket text echo + close handshake |

The larger sample is [`apps/wordfreq/`](apps/wordfreq/) — a
concurrent word-count service with project tests whose built
executable matches the interpreter byte for byte.

## Toolchain

`cargo build -p toto-cli` produces `target/debug/toto`:

| Command | Purpose |
| ------- | ------- |
| `toto run [--workers N] <file.gzv>` | lex, parse, and run a program |
| `toto dev [--workers N] [--drain-timeout SECS] [--opt-level LEVEL] <file.gzv>` | rebuild and restart on every save |
| `toto test` | run the project tests (`tests/*.gzv`, exit 0 = pass) |
| `toto fmt [--check] <file.gzv>...` | format files in place |
| `toto lint [--deny-warnings] <file.gzv>...` | hygiene lints (E05xx warnings) |
| `toto coverage [--fail-under PCT] <file.gzv>...` | LCOV report on stdout |
| `toto doc [--out DIR] <file.gzv>...` | API docs as Markdown |
| `toto build [--release] [--offline]` | build the project executable |
| `toto dist [--release] [--offline]` | self-contained `target/dist/<name>/` layout |
| `toto lsp` | language server on stdio (hover, go-to-definition, diagnostics) |
| `toto init <name>` | scaffold a runnable project |
| `toto add/update/publish/release` | versioned git dependencies (`toto.toml` + `toto.lock`) |
| `toto index add/remove/list` | curate `./toto-index.toml` (bare-name registry) |

## Standard library

Thirty-three frozen modules under [`stdlib/`](stdlib/), imported as
`gzv.std/<name>.gzv` with no project setup required:

`bytes`, `collections`, `compress`, `config`, `context`, `crypto`,
`db`, `ffi`, `ffi_thread`, `fs`, `http`, `io`, `json`, `jwt`,
`ldap`, `log`, `math`, `metrics`, `migrate`, `net`, `oidc`,
`password`, `proto`, `saml`, `secrets`, `smoke`, `strings`,
`time`, `tls`, `toml`, `trace`, `ws`, `yaml`.

Highlights: Postgres/MySQL/SQLite drivers with pooling and
migrations (`db`); OAuth2/OIDC, JWT, passwords, SAML, LDAP
(`oidc`, `jwt`, `password`, `saml`, `ldap`); TLS client/server
(`tls`); HTTP/1.1 routing, middleware, and client (`http`);
WebSocket `ws://` and TLS-wrapped `wss://` (`ws`); SHA-2/AES-GCM/
ECDSA/X.509 (`crypto`); Prometheus metrics (`metrics`);
structured logging (`log`); config formats (`toml`, `yaml`,
`json`, `config`).

## Layout

- `crates/toto-runtime/` — production runtime (GC heap, corosensei
  scheduler, channels/select/scopes, MIR executor, deterministic
  mode).
- `crates/toto-compiler/` — lexer, parser, diagnostics,
  tree-walking interpreter, Phase 2 checker, HIR, MIR, and MIR
  interpreter (differential-tested against the tree-walker).
- `crates/toto-cli/` — the `toto` binary and its integration
  tests (including the Python-oracle WebSocket interop).
- `crates/toto-jit/` — Cranelift backend: Gate + Task modes,
  `toto dev` driver, race detector, opt pipeline.
- `stdlib/` — frozen standard library (`.gzv`) and its test
  suite (`toto test` from `stdlib/`).
- `examples/` — twelve runnable programs (see table above).
- `apps/wordfreq/` — sample concurrent service.
- `tests/corpus/` — golden transcript suite (every `.gzv` pins
  stdout/stderr/exit code, including concurrent and project
  cases with loopback fixtures).
- `bench/` — benchmarks; `scripts/check.sh` — the repo gate.
- `docs/` — decisions (`docs/decisions/`, D1–D8), phase reports
  (`docs/phases/`), policies, GC, releases.
- `spikes/` — isolated throwaway prototypes (GC scheduler,
  stack switching, hot reload, Cranelift, FFI smoke test).

## Shipped waves

Enterprise track (reports in `docs/phases/`):

- **Wave 0** — production foundations: GC targets and policy,
  signing/SBOM pipeline; Linux x86_64 + ARM64 and macOS ARM64
  supported, Windows deferred with evidence.
- **Wave 1** — networking substrate, crypto, execution-context
  ADR; poller proven under M:N.
- **Wave 2** — TLS, HTTP/1.1 framework, structured logging
  (ADR-009), Prometheus metrics, benchmarks.
- **Wave 3** — databases + pooling + migrations, auth
  (OAuth2/OIDC, JWT, passwords, SAML, LDAP), config/secrets,
  reference service with load proof and SSO demo.
- **Wave 4** — OpenTelemetry-compatible tracing, CPU + heap
  profiling, thread dumps, bounded GDB session on AOT symbols,
  graceful shutdown with production drain, `dist` + container
  images.
- **Wave 5** — tooling: LSP (hover, definition, references,
  rename, completion, code actions), `test`/`lint`/`coverage`/
  `doc` gates, package build.

Language track:

- **Wave 6** — the bytes story (`bytes`, hex/base64, integer
  codecs).
- **Wave 7** — package index: user-curated `toto-index.toml`
  plus git tags; no central service by design.
- **Wave 8** — concurrent coverage: deterministic LCOV for
  concurrent programs.
- **Wave 9** — `toto release` + `toto index`: versioned git
  dependencies with `toto.lock`.
- **Wave 10** — WebSocket `ws://` client and server.
- **Wave 11** — TLS-wrapped WebSocket `wss://`, mirroring
  Wave 10 over `tls_*` transport calls.

## Checks

```sh
./scripts/check.sh
```

CI runs the same gate on Linux x86_64 via
[ci.yml](.github/workflows/ci.yml) on push and pull request:
`cargo fmt --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace`, the stdlib suite,
Tier-A/B lint over the repo's own programs, coverage-golden and
registry gates, the `toto doc` surface-completeness gate, and the
wordfreq interpreter-vs-built equivalence proof. macOS and
Linux ARM64 probes run alongside; Windows is informational.

## Policies

- [Stability](docs/stability.md) — what is covered, what is not.
- [Deprecation](docs/deprecation.md) — notice, migration path, period.
- [Support](docs/support.md) — N−1 minors, 12 months.
- [Security](SECURITY.md) — private disclosure process.
- [GC](docs/gc.md) — collector targets, knob, workloads.
- [Releases](docs/release.md) — attestations, SBOM, reproducibility.

## Not in scope

Deliberately not built: raw sockets and packet capture (needs a
capability/privilege story plus deferred FFI surface work —
proposed in `docs/phases/group-c-*.md`, not scheduled); a central
package registry (replaced by curated index + git tags in
Waves 7/9); hostname verification and ALPN in `tlslib` (loopback
contract stands); completion-item docs, trailing-note attachment,
LSP debug protocol, untitled-buffer support, hosted docs site.

## License

Dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE).
See `license = "MIT OR Apache-2.0"` in each crate manifest.
