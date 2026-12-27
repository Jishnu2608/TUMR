"""MATE-027: writes apps/tumr-mate/android/app/src/main/assets/warm-classes.txt.

Mate loads these classes before anybody taps a project. After an update of React Native or Expo:
open a project in TUMR Mate on an emulator (Expo first, then a web project) and run this once for
each. It adds the classes the open project has loaded; `--new` starts an empty list.

  python scripts/mate-warm-classes.py <adb.exe> <serial> [--new]
"""
import re
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

LIST = Path(__file__).resolve().parent.parent / "apps/tumr-mate/android/app/src/main/assets/warm-classes.txt"
THERE = "/data/local/tmp/mate.hprof"
# Android's own classes are loaded already; what the compiler makes up is loaded with its class
WANTED = re.compile(r"(com\.facebook|expo|com\.swmansion|kotlin|kotlinx|androidx|com\.tumr|com\.th3rdwave|com\.reactnative\w*|okhttp3|okio|io\.flutter|coil3?|com\.google|com\.horcrux|com\.bumptech)\.")
NOT = re.compile(r"\$\$Lambda|\[|ExternalSynthetic|^com\.google\.android\.webview")


def classes(dump: bytes) -> set[str]:
    """The names of the loaded classes in a heap dump."""
    at = dump.index(b"\0") + 1
    size = struct.unpack(">I", dump[at : at + 4])[0]
    at += 12
    names, loaded = {}, []
    while at + 9 <= len(dump):
        kind, length = dump[at], struct.unpack(">I", dump[at + 5 : at + 9])[0]
        body = dump[at + 9 : at + 9 + length]
        at += 9 + length
        if kind == 1:
            names[body[:size]] = body[size:].decode("utf8", "replace")
        elif kind == 2:
            loaded.append(body[8 + size : 8 + 2 * size])
    return {names.get(i, "") for i in loaded}


def main() -> None:
    adb = [sys.argv[1], "-P", "5137", "-s", sys.argv[2]]
    sh = lambda c: subprocess.run([*adb, "shell", c], capture_output=True, text=True, check=False).stdout.strip()
    pid = sh("pidof com.tumr.mate:project")
    if not pid:
        sys.exit("no project is open in TUMR Mate")
    sh(f"am dumpheap {pid} {THERE}")
    time.sleep(10)
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / "mate.hprof"
        subprocess.run([*adb, "pull", THERE, str(file)], check=True, capture_output=True)
        found = {c for c in classes(file.read_bytes()) if WANTED.match(c) and not NOT.search(c)}
    sh(f"rm {THERE}")
    before = set() if "--new" in sys.argv else set(LIST.read_text().split())
    LIST.write_text("\n".join(sorted(before | found)) + "\n", newline="\n")
    print(f"{len(found)} loaded now, {len(before | found)} in {LIST.name}")


if __name__ == "__main__":
    main()
