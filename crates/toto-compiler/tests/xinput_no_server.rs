//! X11 input adapter failure paths (no server needed).
//!
//! Every test here runs headless: opening a bogus display fails,
//! unknown handles fail loudly, and the error slot reports. A live
//! X server is required only for actual injection, which Kontrol
//! (the Toto app) exercises — core pins the failure contract.
#![cfg(target_os = "linux")]

#[test]
fn open_bogus_display_fails_loudly() {
    let err = toto_compiler::xinput::open(Some("toto-no-such-display-xyz:99"))
        .expect_err("no such display");
    assert!(err.contains("toto-no-such-display-xyz"), "{err}");
}

#[test]
fn unknown_handles_fail_loudly() {
    assert!(
        toto_compiler::xinput::close(0xDEAD)
            .expect_err("close")
            .contains("unknown display handle")
    );
    assert!(
        toto_compiler::xinput::has_xtest(0xDEAD)
            .expect_err("has_xtest")
            .contains("unknown display handle")
    );
    assert!(
        toto_compiler::xinput::fake_key(0xDEAD, 38, true)
            .expect_err("fake key")
            .contains("unknown display handle")
    );
    assert!(
        toto_compiler::xinput::fake_button(0xDEAD, 1, true)
            .expect_err("fake button")
            .contains("unknown display handle")
    );
    assert!(
        toto_compiler::xinput::fake_motion(0xDEAD, 0, 10, 10)
            .expect_err("fake motion")
            .contains("unknown display handle")
    );
    assert!(
        toto_compiler::xinput::keysym_to_keycode(0xDEAD, 0x61)
            .expect_err("keysym")
            .contains("unknown display handle")
    );
}

/// The FFI dispatch works end to end through a real program
/// (interpreter path): open fails with -1 and a named error.
#[test]
fn toto_open_bogus_display_reports() {
    let src = r#"
unsafe extern "C" {
    fn toto_rt_x11_open(display: *c_char) -> c_int;
    fn toto_rt_x11_last_error() -> string;
}
fn run() -> Result<string, string> {
    let h = toto_rt_x11_open("toto-no-such-display-xyz:99");
    if h >= 0 {
        return Err("unexpectedly opened");
    }
    return Ok(toto_rt_x11_last_error());
}
fn main() -> int {
    println(run());
    return 0;
}
"#;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = toto_compiler::run_source(src, "xinput_no_server.gzv");
        let _ = tx.send(outcome);
    });
    let outcome = rx
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("program stalled");
    match outcome {
        toto_compiler::Outcome::Success { code, stdout } => {
            assert_eq!(code, 0);
            let text = String::from_utf8_lossy(&stdout);
            assert!(text.contains("Ok(x11: cannot open display"), "got: {text}");
        }
        toto_compiler::Outcome::Static(diags) => panic!("static errors: {diags:?}"),
        toto_compiler::Outcome::RuntimePanic { diag, .. } => {
            panic!("runtime panic: {} {}", diag.code, diag.message)
        }
    }
}
