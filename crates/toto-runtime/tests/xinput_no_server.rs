//! X11 adapter through the runtime executor (headless).
//!
//! Opening a bogus display must fail with -1 and a named error
//! (never hang, never panic); the error text names the display.
#![cfg(target_os = "linux")]

use toto_compiler::project;
use toto_runtime::{RuntimeConfig, run_checked};

const PROG: &str = r#"
import "gzv.std/ffi.gzv";

fn run() -> Result<string, string> {
    let h = x11_open("toto-no-such-display-xyz:99");
    let want: Result<int, string> = Err("x11: cannot open display `toto-no-such-display-xyz:99`");
    if h != want {
        return Err("open should fail loudly");
    }
    return Ok("X11-OK");
}
fn main() -> int {
    println(run());
    return 0;
}
"#;

#[test]
fn x11_open_bogus_fails_loudly() {
    let src = PROG.to_string();
    let (project, checked) = project::load_and_check(
        "main.gzv",
        &src,
        &|p| toto_compiler::stdlib::get(p).map(str::to_string),
        &[],
    )
    .expect("xinput case checks");
    let outcome = run_checked(
        &project.program,
        &checked,
        RuntimeConfig {
            workers: 1,
            ..RuntimeConfig::default()
        },
    );
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert_eq!(outcome.stdout, b"Ok(X11-OK)\n");
}
