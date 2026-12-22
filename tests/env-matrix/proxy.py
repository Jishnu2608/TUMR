"""TB-37: a small HTTPS proxy for experiment 8 (standard library only).

Answers CONNECT (and plain HTTP GET) requests, relays the bytes, and writes one line per
connection to the log: the target host and port. The install step then proves that its
downloads went through the proxy (direct connections never show up here).

    python proxy.py --port 3128 --log proxy.log
    python proxy.py --port 3128 --log proxy.log --refuse-local   # like a company proxy (TB-38)

`--refuse-local` refuses connections to this PC (127.0.0.1, localhost, ::1, the emulator's
10.0.2.2), as a proxy on another machine would: it cannot reach this PC's Metro or dev server.
"""
import argparse
import select
import socket
import socketserver
import threading
import time
from urllib.parse import urlsplit

LOCK = threading.Lock()
LOCAL = {"127.0.0.1", "localhost", "::1", "10.0.2.2"}


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        line = self.rfile.readline(65536).decode("latin-1").strip()
        if not line:
            return
        method, target, _ = (line.split(" ") + ["", ""])[:3]
        headers = []
        while True:
            h = self.rfile.readline(65536)
            if h in (b"\r\n", b"\n", b""):
                break
            headers.append(h)
        if method.upper() == "CONNECT":
            host, _, port = target.rpartition(":")
            port = int(port or 443)
        else:
            u = urlsplit(target)
            host, port = u.hostname or "", u.port or 80
        self.server.note(f"{method.upper()} {host}:{port}")
        if self.server.refuse_local and host.strip("[]").lower() in LOCAL:
            self.wfile.write(b"HTTP/1.1 403 Forbidden\r\n\r\n")
            self.server.note(f"  refused (this PC) {host}:{port}")
            return
        try:
            upstream = socket.create_connection((host, port), timeout=30)
        except OSError as e:
            self.wfile.write(b"HTTP/1.1 502 Bad Gateway\r\n\r\n")
            self.server.note(f"  failed {host}:{port}: {e}")
            return
        with upstream:
            if method.upper() == "CONNECT":
                self.wfile.write(b"HTTP/1.1 200 Connection established\r\n\r\n")
            else:
                path = urlsplit(target)
                rel = (path.path or "/") + (f"?{path.query}" if path.query else "")
                upstream.sendall(f"{method} {rel} HTTP/1.1\r\n".encode("latin-1") + b"".join(headers) + b"\r\n")
            self.relay(upstream)

    def relay(self, upstream):
        client = self.connection
        socks = [client, upstream]
        while True:
            r, _, x = select.select(socks, [], socks, 120)
            if x or not r:
                return
            for s in r:
                data = s.recv(65536)
                if not data:
                    return
                (upstream if s is client else client).sendall(data)


class Proxy(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, port, log, refuse_local=False):
        super().__init__(("127.0.0.1", port), Handler)
        self.log = log
        self.refuse_local = refuse_local

    def note(self, text):
        with LOCK, open(self.log, "a", encoding="utf-8") as f:
            f.write(f"{time.strftime('%H:%M:%S')} {text}\n")


if __name__ == "__main__":
    a = argparse.ArgumentParser()
    a.add_argument("--port", type=int, default=3128)
    a.add_argument("--log", default="proxy.log")
    a.add_argument("--refuse-local", action="store_true")
    o = a.parse_args()
    Proxy(o.port, o.log, o.refuse_local).serve_forever()
