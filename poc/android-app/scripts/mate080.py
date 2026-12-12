"""MATE-080 test driver: does every project see only its own data? Emulator only.

usage: python poc/android-app/scripts/mate080.py own [project ...] | kill [first move] | rush
"""
import sys
import mate_start
from poc14 import *
from poc01 import check

mate_start.detect = lambda f, real=detect: "android" if os.path.basename(f) in ANDROID else real(f)
ALL_DATA = ["k-data", "j-data", "e-data", "e-data2", "f-data", "f-data2", "w-data"]


def visit(i, seconds=70):
    """Opens the project and returns what it found in each place."""
    adb("logcat", "-c")
    run, end, m = Sample(folder(i), say=lambda *_: None), None, None
    run.open()
    end = time.time() + seconds
    while time.time() < end and not m:
        m = re.search(rf"CHECK {i} had ([^\r\n]+)", adb("logcat", "-d", "-v", "raw"))
        time.sleep(0.5)
    time.sleep(1.5)
    run.stop()
    return dict(re.findall(r"(\w+)=(\S+)", m.group(1))) if m else None


def moved():
    times = [int(x) for x in re.findall(r"in place after (\d+) ms", adb("logcat", "-d", "-s", "MateData:I"))]
    return f"; folders moved in {times[-1]} ms" if times else ""


def own():
    for turn in ("first", "second", "third"):
        for i in sys.argv[2:] or ALL_DATA:
            found = visit(i)
            want = "-" if turn == "first" else i
            check(f"{turn} visit, {i}", bool(found) and set(found.values()) == {want}, f"{found}{moved()}")


def rush():
    """A project is replaced while it is still starting, ten times, without any pause."""
    good = 0
    for n in range(10):
        for i in ("k-data", "j-data"):
            run = Sample(folder(i), say=lambda *_: None)
            try:
                run.open()
                good += 1
            except (Refused, OSError) as e:
                print("     ", i, e)
    check("opened while the other one was still starting", good == 20, f"{good} of 20")
    for i in ("k-data", "j-data", "f-data"):
        found = visit(i)
        check(f"afterwards {i} has only its own data", bool(found) and set(found.values()) == {i}, str(found))


def kill():
    """Mate is killed after 1, 2, 3 ... moved folders; then both projects are opened again."""
    visit("k-data"), visit("j-data")
    bad = 0
    for n in range(int(sys.argv[2]) if len(sys.argv) > 2 else 1, 25):
        a, b = "k-data", "j-data"  # b was opened last, so its data is in place and has to go first
        run = Sample(folder(a), say=lambda *_: None)
        project, data = run.package()
        mate = hello()
        adb("logcat", "-c")
        try:
            ask({"cmd": "open", "token": mate["token"], "test_kill_after": n, "project": {"id": run.id, **project}, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}, data)
            died = False
        except (OSError, ValueError):
            died = True
        time.sleep(1)
        fa, fb = visit(a), visit(b)
        ok = fa and fb and set(fa.values()) == {a} and set(fb.values()) == {b}
        bad += not ok
        print(f"{'PASS' if ok else 'FAIL'}  killed after move {n}: {'yes' if died else 'no, there were fewer moves'}  {'' if ok else (fa, fb)}", flush=True)
        if not died:
            break
    check("no data lost or mixed", bad == 0)


if __name__ == "__main__":
    globals()[sys.argv[1]]()
