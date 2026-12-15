//! All-interfaces (`0.0.0.0`) binds: the opt-in LAN surface.
//!
//! Loopback stays the default (`listen_loopback` / `bind_udp_loopback`);
//! these tests pin the `_any` variants: the sockaddr builder emits
//! the all-zeros address, a TCP listener accepts loopback
//! connections, a UDP socket round-trips loopback datagrams, and the
//! stdlib wrappers (`net_tcp_listen_any`, `net_udp_bind_any`) work
//! end to end through a real Toto program.
#![cfg(unix)]

use std::time::Duration;

const TCP_PORT: u16 = 48631;
const UDP_PORT: u16 = 48632;

#[test]
fn sockaddr_any_is_all_zeros() {
    let (addr, len) = toto_compiler::netsys::sockaddr_any_v4(48631).expect("any addr");
    assert_eq!(len as usize, addr.len());
    // IPv4 family (2) + big-endian port + 0.0.0.0.
    assert_eq!(u16::from_ne_bytes([addr[0], addr[1]]), 2);
    assert_eq!(u16::from_be_bytes([addr[2], addr[3]]), 48631);
    assert_eq!(&addr[4..8], &[0, 0, 0, 0]);
}

#[test]
fn tcp_listen_any_accepts_loopback() {
    let listener = toto_compiler::netsys::listen_any(TCP_PORT).expect("listen_any");
    let connector = std::thread::spawn(|| {
        std::net::TcpStream::connect(("127.0.0.1", TCP_PORT)).expect("connect")
    });
    let accepted = toto_compiler::netsys::accept_blocking(listener).expect("accept_blocking");
    let _stream = connector.join().expect("connector thread");
    assert!(accepted >= 0);
    toto_compiler::netsys::close(accepted).ok();
    toto_compiler::netsys::close(listener).ok();
}

#[test]
fn udp_bind_any_loopback_roundtrip() {
    let sock = toto_compiler::netsys::bind_udp_any(UDP_PORT).expect("bind_udp_any");
    let peer = std::net::UdpSocket::bind("127.0.0.1:0").expect("peer bind");
    peer.connect(("127.0.0.1", UDP_PORT)).expect("peer connect");
    peer.send(b"hi").expect("peer send");
    match toto_compiler::netsys::udp_recv_from_nb(sock, 64) {
        toto_compiler::netsys::UdpRecvOutcome::Got(bytes, _host, _port) => {
            assert_eq!(bytes, b"hi");
        }
        other => panic!("expected datagram, got {other:?}"),
    }
    toto_compiler::netsys::close(sock).ok();
}

/// The new foreign functions work end to end through a real program
/// (covers the `toto_rt_net_listen_any` / `toto_rt_net_udp_bind_any`
/// dispatch; declared inline like the TLS interop suite so no
/// project loader is needed).
#[test]
fn parse_ipv4_quad_accepts_and_rejects() {
    use toto_compiler::netsys::parse_ipv4_quad;
    assert_eq!(parse_ipv4_quad("224.0.0.251"), Ok([224, 0, 0, 251]));
    assert_eq!(parse_ipv4_quad("127.0.0.1"), Ok([127, 0, 0, 1]));
    assert!(parse_ipv4_quad("999.0.0.1").is_err());
    assert!(parse_ipv4_quad("1.2.3").is_err());
    assert!(parse_ipv4_quad("1.2.3.4.5").is_err());
    assert!(parse_ipv4_quad("abc").is_err());
    assert!(parse_ipv4_quad("").is_err());
}

#[test]
fn term_blob_len_matches_platform_termios() {
    // glibc x86_64 termios is 60 bytes; macOS is 68.
    #[cfg(target_os = "linux")]
    assert_eq!(toto_compiler::netsys::termios_blob_len(), 60);
    #[cfg(target_os = "macos")]
    assert_eq!(toto_compiler::netsys::termios_blob_len(), 68);
}

#[test]
fn term_restore_rejects_wrong_size_blob() {
    let err = toto_compiler::netsys::term_restore(0, &[0u8; 3]).expect_err("size");
    assert_eq!(err, "terminal settings blob has the wrong size");
}

#[test]
fn term_make_raw_refuses_non_terminal() {
    // A UDP socket is a valid fd but not a terminal: loud error,
    // never a silent no-op.
    let sock = toto_compiler::netsys::bind_udp_loopback(48664).expect("bind");
    let err = toto_compiler::netsys::term_make_raw(sock).expect_err("not a tty");
    assert!(!err.is_empty(), "error names the failure");
    toto_compiler::netsys::close(sock).ok();
}

#[test]
fn toto_listen_any_and_udp_bind_any_close_clean() {
    let src = format!(
        "unsafe extern \"C\" {{\n    fn toto_rt_net_listen_any(port: c_int) -> c_int;\n    fn toto_rt_net_udp_bind_any(port: c_int) -> c_int;\n    fn toto_rt_net_close(sock: c_int) -> c_int;\n}}\nfn main() -> int {{\n    let l = toto_rt_net_listen_any({TCP_PORT});\n    if l < 0 {{\n        println(\"listen_any failed\");\n        return 1;\n    }}\n    println(toto_rt_net_close(l));\n    let u = toto_rt_net_udp_bind_any({UDP_PORT});\n    if u < 0 {{\n        println(\"bind_any failed\");\n        return 1;\n    }}\n    println(toto_rt_net_close(u));\n    return 0;\n}}\n"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = toto_compiler::run_source(&src, "net_bind_any.gzv");
        let _ = tx.send(outcome);
    });
    let outcome = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("program stalled");
    match outcome {
        toto_compiler::Outcome::Success { code, .. } => assert_eq!(code, 0),
        toto_compiler::Outcome::Static(diags) => panic!("static errors: {diags:?}"),
        toto_compiler::Outcome::RuntimePanic { diag, .. } => {
            panic!("runtime panic: {} {}", diag.code, diag.message)
        }
    }
}
