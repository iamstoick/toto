//! WebSocket interop against an independent oracle (Wave 10).
//!
//! `ws_ref.py` (stdlib-only Python, no third-party deps) is a
//! hand-rolled RFC 6455 peer: it shares no code with
//! `gzv.std/ws`. Two directions, each fully scripted (no
//! sleeps — READY lines synchronize, watchdogs kill and name
//! the hanging side instead of hanging the suite):
//!
//! - toto client vs Python server: handshake, masked "hello",
//!   unmasked echo, masked close, close echo.
//! - Python client vs toto server: the mirror image.
//!
//! Ports 48623-48624 (ws) and 48633-48634 (wss) are unique
//! to this file (corpus uses 48621-48622 for toto-vs-toto,
//! proj29 uses 48631-48632, 4851x/4842x are taken).
//! Skipped without `python3` (same gate pattern as the git
//! tests' `git_available`).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn toto_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_toto"))
}

fn ref_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("ws_ref.py")
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = workspace_root()
        .join("target")
        .join("ws-interop")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

/// Run `toto run <file>` with the scratch dir as CWD (so
/// relative fixture paths like `fixtures/` resolve). Returns
/// (exit code, stdout).
fn run_toto(prog: &std::path::Path) -> (i32, String) {
    let out = Command::new(toto_bin())
        .arg("run")
        .arg(prog)
        .current_dir(prog.parent().expect("prog dir"))
        .output()
        .expect("toto runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn python3_available() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Block until a child-created ready file appears (deadline
/// names the straggler instead of hanging the suite).
fn wait_for_ready(path: &Path, what: &str) {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if path.is_file() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{what}: server never signalled readiness");
}

/// A child that prints READY when serving; killed on drop.
/// Stdout is drained by a reader thread (a full pipe would
/// wedge a verbose child); stderr is inherited for failure
/// context.
struct ReadyChild {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
}

impl ReadyChild {
    fn spawn(mut cmd: Command, what: &'static str) -> Self {
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|_| panic!("spawn {what}"));
        let out = child.stdout.take().expect("child stdout");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name(format!("{what}-drain"))
            .spawn(move || {
                let mut reader = BufReader::new(out);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    let _ = tx.send(std::mem::take(&mut line));
                }
            })
            .expect("drain thread");
        ReadyChild { child, lines: rx }
    }

    fn wait_ready(&self, what: &str) {
        match self.lines.recv_timeout(Duration::from_secs(20)) {
            Ok(line) if line.trim() == "READY" => {}
            Ok(line) => panic!("{what} printed {line:?} instead of READY"),
            Err(_) => panic!("{what} never printed READY (killed on drop)"),
        }
    }

    fn wait_exit(mut self, what: &str) -> i32 {
        // Draining already happens on the reader thread; joining
        // here would hang a wedged child, so bound the wait and
        // kill loudly instead.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.code().unwrap_or(-1),
                Ok(None) => {
                    if std::time::Instant::now() > deadline {
                        panic!("{what} did not exit (killed on drop)");
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => panic!("wait {what}: {e}"),
            }
        }
    }
}

impl Drop for ReadyChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const TOTO_CLIENT: &str = "import \"gzv.std/ws.gzv\";\nimport \"gzv.std/net.gzv\";\nfn run() -> Result<string, string> {\n    let sock = ws_connect(\"127.0.0.1\", 48623, \"/chat\")?;\n    ws_send_text(sock, \"hello\")?;\n    let echo = ws_recv(sock)?;\n    if echo.kind != \"text\" || echo.text != \"hello\" {\n        return Err(\"bad echo\");\n    }\n    ws_send_close(sock)?;\n    let bye = ws_recv(sock)?;\n    if bye.kind != \"close\" {\n        return Err(\"no close echo\");\n    }\n    net_close(sock)?;\n    return Ok(\"WS-CLIENT-OK\");\n}\nfn main() -> int {\n    let r = run();\n    let want: Result<string, string> = Ok(\"WS-CLIENT-OK\");\n    if r == want {\n        println(\"ok\");\n        return 0;\n    }\n    println(r);\n    return 1;\n}\n";

const TOTO_SERVER: &str = "import \"gzv.std/ws.gzv\";\nimport \"gzv.std/net.gzv\";\nimport \"gzv.std/http.gzv\";\nimport \"gzv.std/io.gzv\";\nfn run() -> Result<string, string> {\n    let listener = net_tcp_listen(48624)?;\n    write_lines(\"ready\", [\"up\"]);\n    let conn = ws_accept(listener)?;\n    let msg = ws_server_recv(conn)?;\n    if msg.kind != \"text\" {\n        return Err(\"bad msg\");\n    }\n    ws_send_raw(conn, 1, http_text_to_bytes(msg.text)?)?;\n    let bye = ws_server_recv(conn)?;\n    if bye.kind != \"close\" {\n        return Err(\"no close\");\n    }\n    ws_send_raw(conn, 8, [])?;\n    net_close(conn)?;\n    net_close(listener)?;\n    return Ok(\"WS-SERVER-OK\");\n}\nfn main() -> int {\n    let r = run();\n    let want: Result<string, string> = Ok(\"WS-SERVER-OK\");\n    if r == want {\n        println(\"ok\");\n        return 0;\n    }\n    println(r);\n    return 1;\n}\n";

fn run_toto_file(path: &std::path::Path) -> (i32, String) {
    let out = Command::new(toto_bin())
        .arg("run")
        .arg(path)
        .output()
        .expect("toto runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn toto_client_against_reference_server() {
    if !python3_available() {
        eprintln!("skipped: no python3");
        return;
    }
    let dir = scratch_dir("toto-client");
    let prog = dir.join("main.gzv");
    std::fs::write(&prog, TOTO_CLIENT).expect("write client");
    let server = ReadyChild::spawn(
        {
            let mut c = Command::new("python3");
            c.arg(ref_script()).arg("server").arg("48623");
            c
        },
        "ws_ref server",
    );
    server.wait_ready("ws_ref server");
    let (code, out) = run_toto_file(&prog);
    let server_code = server.wait_exit("ws_ref server");
    assert_eq!(server_code, 0, "reference server failed");
    assert_eq!(code, 0, "toto client failed: {out}");
    assert!(out.contains("ok"), "unexpected stdout: {out}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn repo_pem(name: &str) -> String {
    std::fs::read_to_string(
        workspace_root()
            .join("tests")
            .join("corpus")
            .join("project")
            .join("proj15_tls_echo")
            .join("fixtures")
            .join(name),
    )
    .unwrap_or_else(|_| panic!("read {name}"))
}

const TOTO_WSS_CLIENT: &str = "import \"gzv.std/ws.gzv\";\nimport \"gzv.std/net.gzv\";\nfn run(ca_path: string) -> Result<string, string> {\n    let ca = read_file(ca_path);\n    let sock = wss_connect(\"127.0.0.1\", 48633, \"/chat\", ca)?;\n    wss_send_text(sock, \"hello\")?;\n    let echo = wss_recv(sock)?;\n    if echo.kind != \"text\" || echo.text != \"hello\" {\n        return Err(\"bad echo\");\n    }\n    wss_send_close(sock)?;\n    let bye = wss_recv(sock)?;\n    if bye.kind != \"close\" {\n        return Err(\"no close echo\");\n    }\n    net_close(sock)?;\n    return Ok(\"WSS-CLIENT-OK\");\n}\nfn main() -> int {\n    let r = run(\"/CA\");\n    let want: Result<string, string> = Ok(\"WSS-CLIENT-OK\");\n    if r == want {\n        println(\"ok\");\n        return 0;\n    }\n    println(r);\n    return 1;\n}\n";

const TOTO_WSS_SERVER: &str = "import \"gzv.std/ws.gzv\";\nimport \"gzv.std/net.gzv\";\nimport \"gzv.std/http.gzv\";\nimport \"gzv.std/io.gzv\";\nimport \"gzv.std/tls.gzv\";\nfn run(cert_path: string, key_path: string) -> Result<string, string> {\n    let listener = net_tcp_listen(48634)?;\n    write_lines(\"ready\", [\"up\"]);\n    let cert = read_file(cert_path);\n    let key = read_file(key_path);\n    let conn = wss_accept(listener, cert, key)?;\n    let msg = wss_server_recv(conn)?;\n    if msg.kind != \"text\" {\n        return Err(\"bad msg\");\n    }\n    wss_send_raw(conn, 1, http_text_to_bytes(msg.text)?)?;\n    let bye = wss_server_recv(conn)?;\n    if bye.kind != \"close\" {\n        return Err(\"no close\");\n    }\n    wss_send_raw(conn, 8, [])?;\n    net_close(listener)?;\n    return Ok(\"WSS-SERVER-OK\");\n}\nfn main() -> int {\n    let r = run(\"/CERT\", \"/KEY\");\n    let want: Result<string, string> = Ok(\"WSS-SERVER-OK\");\n    if r == want {\n        println(\"ok\");\n        return 0;\n    }\n    println(r);\n    return 1;\n}\n";

#[test]
fn toto_wss_client_against_python_tls_server() {
    if !python3_available() {
        eprintln!("skipped: no python3");
        return;
    }
    let dir = scratch_dir("toto-wss-client");
    let ca = repo_pem("ca.pem");
    std::fs::write(dir.join("ca.pem"), &ca).expect("write ca");
    let prog = dir.join("main.gzv");
    std::fs::write(&prog, TOTO_WSS_CLIENT.replace("/CA", "ca.pem")).expect("write client");
    let cert = repo_pem("server-cert.pem");
    let key = repo_pem("server-key.pem");
    std::fs::write(dir.join("server-cert.pem"), &cert).expect("write cert");
    std::fs::write(dir.join("server-key.pem"), &key).expect("write key");
    let server = ReadyChild::spawn(
        {
            let mut c = Command::new("python3");
            c.arg(ref_script())
                .arg("server")
                .arg("48633")
                .arg(dir.join("server-cert.pem"))
                .arg(dir.join("server-key.pem"));
            c
        },
        "ws_ref tls server",
    );
    server.wait_ready("ws_ref tls server");
    let (code, out) = run_toto(&prog);
    let server_code = server.wait_exit("ws_ref tls server");
    assert_eq!(server_code, 0, "reference TLS server failed");
    assert_eq!(code, 0, "toto wss client failed: {out}");
    assert!(out.contains("ok"), "unexpected stdout: {out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn python_client_against_toto_wss_server() {
    if !python3_available() {
        eprintln!("skipped: no python3");
        return;
    }
    let dir = scratch_dir("toto-wss-server");
    let prog = dir.join("main.gzv");
    std::fs::write(
        &prog,
        TOTO_WSS_SERVER
            .replace("/CERT", "server-cert.pem")
            .replace("/KEY", "server-key.pem"),
    )
    .expect("write server");
    let cert = repo_pem("server-cert.pem");
    let key = repo_pem("server-key.pem");
    std::fs::write(dir.join("server-cert.pem"), &cert).expect("write cert");
    std::fs::write(dir.join("server-key.pem"), &key).expect("write key");
    let ca = repo_pem("ca.pem");
    let ca_path = dir.join("ca.pem");
    std::fs::write(&ca_path, &ca).expect("write ca");
    let server = ReadyChild::spawn(
        {
            let mut c = Command::new(toto_bin());
            c.arg("run").arg(&prog).current_dir(&dir);
            c
        },
        "toto wss server",
    );
    wait_for_ready(&dir.join("ready"), "toto wss server");
    let client = Command::new("python3")
        .arg(ref_script())
        .arg("client")
        .arg("48634")
        .arg(&ca_path)
        .output()
        .expect("python tls client runs");
    assert!(
        client.status.success(),
        "python tls client failed: {}",
        String::from_utf8_lossy(&client.stderr)
    );
    let server_code = server.wait_exit("toto wss server");
    assert_eq!(server_code, 0, "toto wss server failed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn python_client_against_toto_server() {
    if !python3_available() {
        eprintln!("skipped: no python3");
        return;
    }
    let dir = scratch_dir("toto-server");
    let prog = dir.join("main.gzv");
    std::fs::write(&prog, TOTO_SERVER).expect("write server");
    let server = ReadyChild::spawn(
        {
            let mut c = Command::new(toto_bin());
            c.arg("run").arg(&prog).current_dir(&dir);
            c
        },
        "toto server",
    );
    // The toto server writes a ready file once listening (its
    // stdout stays buffered until exit, so READY lines can't
    // synchronize here); the client drives from there.
    wait_for_ready(&dir.join("ready"), "toto server");
    let client = Command::new("python3")
        .arg(ref_script())
        .arg("client")
        .arg("48624")
        .output()
        .expect("python client runs");
    assert!(
        client.status.success(),
        "python client failed: {}",
        String::from_utf8_lossy(&client.stderr)
    );
    let server_code = server.wait_exit("toto server");
    assert_eq!(server_code, 0, "toto server failed");
    let _ = std::fs::remove_dir_all(&dir);
}
