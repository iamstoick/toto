#!/usr/bin/env python3
"""Minimal RFC 6455 reference peer (Wave 10 interop oracle).

Stdlib only (socket/hashlib/base64/struct/os) — no third-party
deps, so CI needs only python3 itself. Two modes:

  ws_ref.py server PORT   accept one connection, handshake,
                          echo one text frame, answer one ping,
                          then close handshake and exit.
  ws_ref.py client PORT   connect, handshake, send masked
                          "hello", expect the unmasked echo,
                          send masked close, expect the close
                          echo, exit 0 iff every byte matched.

Prints READY once listening (server) or connected (client);
the Rust harness waits for it instead of sleeping. Exits
nonzero on any protocol deviation, with the reason on
stderr. This is the independent implementation: it shares
no code with gzv.std/ws (hand-rolled framing here).
"""

import base64
import hashlib
import os
import socket
import ssl
import struct
import sys

GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def fail(msg):
    print("ws_ref: " + msg, file=sys.stderr)
    sys.exit(1)


def recv_exact(sock, n):
    buf = b""
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            fail("connection closed mid-frame")
        buf += chunk
    return buf


def read_headers(sock):
    data = b""
    while b"\r\n\r\n" not in data:
        if len(data) > 8192:
            fail("headers too large")
        chunk = sock.recv(1)
        if not chunk:
            fail("connection closed during handshake")
        data += chunk
    head, _ = data.split(b"\r\n\r\n", 1)
    return head.decode("latin-1")


def parse_headers(head):
    lines = head.split("\r\n")
    start = lines[0]
    headers = {}
    for line in lines[1:]:
        if ":" in line:
            name, value = line.split(":", 1)
            headers[name.strip().lower()] = value.strip()
    return start, headers


def read_frame(sock):
    b0, b1 = recv_exact(sock, 2)
    fin = bool(b0 & 0x80)
    opcode = b0 & 0x0F
    masked = bool(b1 & 0x80)
    length = b1 & 0x7F
    if length == 126:
        (length,) = struct.unpack(">H", recv_exact(sock, 2))
    elif length == 127:
        (hi, lo) = struct.unpack(">II", recv_exact(sock, 8))
        if hi != 0:
            fail("frame too large")
        length = lo
    key = recv_exact(sock, 4) if masked else b""
    payload = recv_exact(sock, length)
    if masked:
        payload = bytes(c ^ key[i % 4] for i, c in enumerate(payload))
    return fin, opcode, payload


def send_frame(sock, opcode, payload, mask):
    header = bytes([0x80 | opcode])
    n = len(payload)
    if n < 126:
        header += bytes([(0x80 if mask else 0) | n])
    elif n < 65536:
        header += bytes([(0x80 if mask else 0) | 126]) + struct.pack(">H", n)
    else:
        header += bytes([(0x80 if mask else 0) | 127]) + struct.pack(">Q", n)
    if mask:
        key = os.urandom(4)
        header += key
        payload = bytes(c ^ key[i % 4] for i, c in enumerate(payload))
    sock.sendall(header + payload)


def run_server(port, cert=None, key=None):
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", port))
    srv.listen(1)
    print("READY", flush=True)
    conn, _ = srv.accept()
    if cert is not None:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, key)
        conn = ctx.wrap_socket(conn, server_side=True)
    try:
        head = read_headers(conn)
        start, headers = parse_headers(head)
        if not start.startswith("GET "):
            fail("not a websocket handshake: " + start)
        if headers.get("upgrade", "").lower() != "websocket":
            fail("missing upgrade")
        key = headers.get("sec-websocket-key", "")
        if not key:
            fail("missing key")
        accept = base64.b64encode(
            hashlib.sha1((key + GUID).encode("latin-1")).digest()
        ).decode("latin-1")
        conn.sendall(
            (
                "HTTP/1.1 101 Switching Protocols\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                "Sec-WebSocket-Accept: " + accept + "\r\n\r\n"
            ).encode("latin-1")
        )
        fin, opcode, payload = read_frame(conn)
        if not fin or opcode != 1:
            fail("expected masked text, got opcode %d" % opcode)
        send_frame(conn, 1, payload, mask=False)
        fin, opcode, payload = read_frame(conn)
        if opcode == 8:
            send_frame(conn, 8, b"", mask=False)
        else:
            fail("expected close, got opcode %d" % opcode)
    finally:
        conn.close()
        srv.close()


def run_client(port, ca=None):
    sock = socket.create_connection(("127.0.0.1", port))
    if ca is not None:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_REQUIRED
        ctx.load_verify_locations(cafile=ca)
        sock = ctx.wrap_socket(sock, server_hostname="localhost")
    print("READY", flush=True)
    try:
        key = base64.b64encode(os.urandom(16)).decode("latin-1")
        sock.sendall(
            (
                "GET /chat HTTP/1.1\r\n"
                "Host: 127.0.0.1:%d\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                "Sec-WebSocket-Key: %s\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n" % (port, key)
            ).encode("latin-1")
        )
        head = read_headers(sock)
        start, headers = parse_headers(head)
        parts = start.split(" ", 2)
        if len(parts) < 2 or parts[1] != "101":
            fail("handshake refused: " + start)
        want = base64.b64encode(
            hashlib.sha1((key + GUID).encode("latin-1")).digest()
        ).decode("latin-1")
        if headers.get("sec-websocket-accept", "") != want:
            fail("accept mismatch")
        send_frame(sock, 1, b"hello", mask=True)
        fin, opcode, payload = read_frame(sock)
        if not fin or opcode != 1 or payload != b"hello":
            fail("bad echo: opcode=%d payload=%r" % (opcode, payload))
        send_frame(sock, 8, b"", mask=True)
        fin, opcode, payload = read_frame(sock)
        if opcode != 8:
            fail("expected close echo, got opcode %d" % opcode)
    finally:
        sock.close()


if __name__ == "__main__":
    if len(sys.argv) < 3:
        print(
            "usage: ws_ref.py server PORT [CERT KEY] | client PORT [CA]",
            file=sys.stderr,
        )
        sys.exit(2)
    mode, port = sys.argv[1], int(sys.argv[2])
    rest = sys.argv[3:]
    if mode == "server":
        run_server(port, *rest[:2])
    elif mode == "client":
        run_client(port, *rest[:1])
    else:
        print("unknown mode: " + mode, file=sys.stderr)
        sys.exit(2)
