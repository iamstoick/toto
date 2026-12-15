//! UTF-8 codec, multicast join, and terminal raw mode through the
//! runtime executor (interpreter coverage lives in
//! `toto-compiler/tests/net_bind_any.rs`).
//!
//! The green program round-trips a string through the codec, joins
//! a multicast group on a loopback-bound socket, and checks the
//! deterministic restore-size error. A second program proves
//! `term_make_raw` refuses a non-terminal (exit 1): the refusal
//! text comes from the OS (`strerror`), so only the exit code is
//! pinned, never the wording.
#![cfg(unix)]

use toto_compiler::project;
use toto_runtime::{RuntimeConfig, run_checked};

fn run_src(src: &str) -> toto_runtime::RtOutcome {
    let (project, checked) = project::load_and_check(
        "main.gzv",
        src,
        &|p| toto_compiler::stdlib::get(p).map(str::to_string),
        &[],
    )
    .expect("case checks");
    run_checked(
        &project.program,
        &checked,
        RuntimeConfig {
            workers: 1,
            ..RuntimeConfig::default()
        },
    )
}

const GREEN: &str = r#"
import "gzv.std/bytes.gzv";
import "gzv.std/net.gzv";
import "gzv.std/io.gzv";

fn check(cond: bool, msg: string) -> Result<bool, string> {
    if cond {
        return Ok(true);
    } else {
        return Err(msg);
    }
}

fn run() -> Result<string, string> {
    let enc = bytes_utf8_encode("café");
    check(enc == [99, 97, 102, 195, 169], "encode")?;
    check(bytes_utf8_decode(enc)? == "café", "roundtrip")?;
    let want: Result<string, string> = Err("decode: invalid UTF-8");
    check(bytes_utf8_decode([255]) == want, "decode loud")?;
    let sock = net_udp_bind(48661)?;
    check(net_udp_join_group(sock, "224.0.0.251")? == 0, "join")?;
    check(net_close(sock)? == 0, "close")?;
    let sock2 = net_udp_bind(48662)?;
    let want_size: Result<int, string> = Err("terminal settings blob has the wrong size");
    check(term_restore(sock2, []) == want_size, "restore validates size")?;
    check(net_close(sock2)? == 0, "close2")?;
    return Ok("GREEN-OK");
}

fn main() -> int {
    println(run());
    return 0;
}
"#;

#[test]
fn str_join_restore_green_path() {
    let outcome = run_src(GREEN);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_eq!(outcome.stdout, b"Ok(GREEN-OK)\n");
}

const RAW_REFUSED: &str = r#"
import "gzv.std/net.gzv";
import "gzv.std/io.gzv";

fn run() -> Result<string, string> {
    let sock = net_udp_bind(48663)?;
    // Sockets are not terminals: raw mode must refuse. `?` turns
    // the refusal into the program's failure (exit 1).
    let saved = term_make_raw(sock)?;
    println(len(saved));
    return Ok("RAW-UNEXPECTEDLY-OK");
}

fn main() -> int {
    println(run());
    return 0;
}
"#;

#[test]
fn term_make_raw_refuses_non_terminal() {
    let outcome = run_src(RAW_REFUSED);
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    // The refusal surfaces as a printed `Err` (the OS wording is
    // deliberately not pinned); success would print `Ok(..)`.
    let text = String::from_utf8_lossy(&outcome.stdout);
    assert!(
        text.starts_with("Err("),
        "raw mode on a socket must fail, got: {text}"
    );
}
