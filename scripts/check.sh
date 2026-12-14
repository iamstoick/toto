#!/bin/sh
# Repo gate: formatting, lints, tests. CI (.github/workflows/ci.yml)
# runs this script on push and pull request, Linux x86_64.
set -eu
cd "$(dirname "$0")/.."
# Fall back to a user-local toolchain when cargo is not on PATH.
if ! command -v cargo >/dev/null 2>&1; then
    for d in "${CARGO_HOME:-$HOME/.cargo}/bin" "$HOME/.cargo/bin"; do
        if [ -x "$d/cargo" ]; then
            PATH="$d:$PATH"
            break
        fi
    done
fi
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
# --nocapture: test stdout (notably the JIT compile-time table) is
# preserved in CI logs for the phase report.
cargo test --locked --workspace -- --nocapture
# stdlib suite: the toolchain's own test project must stay green.
# (`toto test` exits 1 on any failure; `set -eu` fails the gate.)
cargo build --locked -p toto-cli
(cd stdlib && ../target/debug/toto test)
# wordfreq sample app (Phase 5, Stage 5): project tests green, and
# the built executable matches the interpreter byte-for-byte.
(cd apps/wordfreq && ../../target/debug/toto test)
# NOTE: `toto build` writes `report.json` next to the project; the
# gate removes it so the tree stays clean (it is gitignored).
# Outputs go to a fresh mktemp dir so parallel gate runs cannot collide.
tmpdir=$(mktemp -d "${TMPDIR:-/tmp}/wordfreq_cmp.XXXXXX")
(cd apps/wordfreq && ../../target/debug/toto run main.gzv > "$tmpdir/interp.out" && ../../target/debug/toto build >/dev/null && rm -f report.json && ./target/wordfreq > "$tmpdir/built.out" && cmp "$tmpdir/interp.out" "$tmpdir/built.out" && rm -f report.json)
rm -rf "$tmpdir"
