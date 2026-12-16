"""POC-20: Mate over Wi-Fi, paired through a QR code (FD-11).

usage: python poc/android-app/scripts/mate_wifi.py serve      shows the QR codes, waits for Mate
The PC is the server: Mate connects to it, so the phone opens no port. Two QR codes:
  1. install: the phone's browser downloads Mate (the real one comes from GitHub Releases)
  2. pair: opens Mate with the PC's address, a one-time key and the certificate's fingerprint
Windows asks once whether Python may accept connections on this network: the owner answers.
"""
import hashlib, http.server, json, os, secrets, socket, ssl, subprocess, sys, threading, time

sys.path.insert(0, os.environ.get("MATE_PYLIB", r"D:\UXA\pylib"))  # the qrcode package, POC-20 download

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
WORK = os.environ.get("MATE_WIFI", r"D:\UXA\wifi")
APK = os.path.join(ROOT, "host", "app", "build", "outputs", "apk", "debug", "app-debug.apk")
HTTP_PORT, LINK_PORT = 47100, 47101
KEY_LIFETIME = int(os.environ.get("MATE_KEY_SECONDS", "300"))  # the product shows a fresh code instead


def lan_ip():
    """The address the phone can reach; asks the system's route, sends nothing."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.connect(("192.0.2.1", 9))
        return s.getsockname()[0]


def certificate():
    os.makedirs(WORK, exist_ok=True)
    cert, key = os.path.join(WORK, "pc.crt"), os.path.join(WORK, "pc.key")
    if not os.path.exists(cert):
        # a config of its own: a setting left by other software (OPENSSL_CONF) must not break this
        conf = os.path.join(WORK, "openssl.cnf")
        open(conf, "w", encoding="ascii").write("[req]\ndistinguished_name = dn\n[dn]\n")
        subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "30",
                        "-keyout", key, "-out", cert, "-subj", "/CN=TUMR on this PC"], check=True, capture_output=True, env={**os.environ, "OPENSSL_CONF": conf})
    der = ssl.PEM_cert_to_DER_cert(open(cert, encoding="ascii").read())
    return cert, key, hashlib.sha256(der).hexdigest()


def qr_png(text, path):
    import qrcode  # POC-20 download
    qrcode.make(text, border=2, box_size=8).save(path)


class Pairing:
    def __init__(self):
        self.key, self.made, self.used = secrets.token_urlsafe(24), time.time(), False

    def accepts(self, key):
        ok = not self.used and secrets.compare_digest(key, self.key) and time.time() - self.made < KEY_LIFETIME
        self.used = self.used or ok
        return ok


class Link:
    """The paired connection: the same requests as over USB."""

    def __init__(self, conn):
        self.conn, self.file = conn, conn.makefile("rb")

    def ask(self, request, body=b""):
        self.conn.sendall((json.dumps(request) + "\n").encode() + body)
        answer = json.loads(self.file.readline())
        return answer


def serve(on_link):
    ip = lan_ip()
    cert, key, fingerprint = certificate()
    pairing = Pairing()
    pair_url = f"tumrmate://pair?h={ip}&p={LINK_PORT}&k={pairing.key}&f={fingerprint}"

    class Pages(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/mate.apk" and os.path.exists(APK):
                body, kind = open(APK, "rb").read(), "application/vnd.android.package-archive"
            elif self.path == "/pair":
                # a camera opens web addresses; this page hands the pairing link to Mate
                body = f'<html><meta name="viewport" content="width=device-width"><body style="font:20px sans-serif;padding:24px"><h2>TUMR Mate</h2><p><a href="{pair_url}">Connect Mate to this PC</a></p><p style="margin-top:60px;font-size:14px">Test only: <a href="{pair_url.replace(fingerprint, "0" * 64)}">a link with another PC\'s fingerprint</a></p></body></html>'.encode()
                kind = "text/html"
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            print(f"  phone asked for {self.path}", flush=True)

        def log_message(self, *_):
            pass

    web = http.server.ThreadingHTTPServer(("0.0.0.0", HTTP_PORT), Pages)
    threading.Thread(target=web.serve_forever, daemon=True).start()
    os.makedirs(os.path.join(ROOT, "results", "poc-20"), exist_ok=True)
    qr_png(f"http://{ip}:{HTTP_PORT}/mate.apk", os.path.join(WORK, "qr-install.png"))
    qr_png(f"http://{ip}:{HTTP_PORT}/pair", os.path.join(WORK, "qr-pair.png"))
    print("QR codes:", os.path.join(WORK, "qr-install.png"), os.path.join(WORK, "qr-pair.png"), flush=True)

    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.load_cert_chain(cert, key)
    listener = socket.create_server(("0.0.0.0", LINK_PORT))
    print("waiting for Mate", flush=True)
    while True:
        raw, addr = listener.accept()
        try:
            conn = tls.wrap_socket(raw, server_side=True)
            first = json.loads(conn.makefile("rb").readline() or b"{}")
        except (ssl.SSLError, OSError, ValueError) as e:
            print("  refused a connection:", type(e).__name__, flush=True)
            raw.close()
            continue
        if not pairing.accepts(first.get("key", "")):
            print("  refused: wrong, used or old pairing key", flush=True)
            conn.close()
            continue
        print(f"  paired: {first.get('device')}", flush=True)
        # one thread per paired link: the listener keeps answering (and refusing) others meanwhile
        threading.Thread(target=lambda c=conn: (on_link(Link(c), pairing), c.close()), daemon=True).start()


def stranger(ip, key):
    """Another device on the network: knows the address, not the key (or an old one)."""
    tls = ssl.create_default_context()
    tls.check_hostname, tls.verify_mode = False, ssl.CERT_NONE
    with socket.create_connection((ip, LINK_PORT), 5) as raw, tls.wrap_socket(raw) as c:
        c.sendall((json.dumps({"key": key, "device": "stranger"}) + "\n").encode())
        c.settimeout(5)
        try:
            return "got an answer" if c.recv(100) else "closed without an answer"
        except (TimeoutError, OSError):
            return "closed without an answer"


def session(link, pairing):
    """What runs over Wi-Fi once Mate is paired."""
    from poc01 import check
    t0 = time.time()
    mate = link.ask({"cmd": "hello"})
    check("over Wi-Fi: Mate answers", "token" in mate, f"Android {mate.get('android')}, {time.time() - t0:.2f} s")
    for name, kind, path in (("Kotlin sample", "apk", os.path.join(ROOT, "..", "..", "sample-app", "sample-kotlin", "app", "build", "outputs", "apk", "debug", "app-debug.apk")),
                             ("Java sample", "apk", os.path.join(ROOT, "..", "..", "sample-app", "sample-java", "app", "build", "outputs", "apk", "debug", "app-debug.apk"))):
        data = open(path, "rb").read()
        token = link.ask({"cmd": "hello"})["token"]
        t0 = time.time()
        answer = link.ask({"cmd": "open", "token": token, "project": {"id": name.lower().replace(" ", "-"), "framework": kind, "entry": name.lower().replace(" ", "-"), "component": name, "name": name},
                           "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}, data)
        check(f"over Wi-Fi: {name} opens ({len(data) / 1e6:.1f} MB sent)", answer.get("ok") is True, f"{time.time() - t0:.1f} s {answer.get('error', '')}")
        time.sleep(4)
    data = open(os.path.join(ROOT, "projects", "kotlin-k", "app", "build", "outputs", "apk", "debug", "app-debug.apk"), "rb").read()
    token = link.ask({"cmd": "hello"})["token"]
    bad = link.ask({"cmd": "open", "token": "0" * 32, "project": {"id": "x", "framework": "apk", "entry": "x", "component": "x", "name": "x"}, "size": 0, "sha256": ""})
    check("over Wi-Fi: a wrong token is refused", "wrong token" in bad.get("error", ""))
    token = link.ask({"cmd": "hello"})["token"]
    answer = link.ask({"cmd": "install", "token": token, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}, data)
    check("over Wi-Fi: Full build handed to Android's installer", answer.get("ok") is True, answer.get("error", "now the phone asks"))
    print("  >>> on the phone: allow Mate to install apps if asked, then confirm the install", flush=True)
    last = None
    for _ in range(60):
        now = link.ask({"cmd": "status"}).get("install")
        if now != last:
            print(f"  install: {now}", flush=True)
            last = now
        if now and now.startswith("result"):
            break
        time.sleep(3)
    check("over Wi-Fi: Full build installed", bool(last) and last.startswith("result 0"), last or "")
    for n in range(36):  # keep the link open: the owner can test more, and pull the plug
        time.sleep(5)
        try:
            link.ask({"cmd": "hello"})
        except (OSError, ValueError):
            print(f"  link ended after {n * 5 + 5} s more", flush=True)
            return
    print("  link still alive after 3 minutes", flush=True)


if __name__ == "__main__":
    serve(session)
