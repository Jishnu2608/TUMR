"""The hardware tests on a real phone, together with the owner (MATE-007, MATE-015).

usage: python poc/android-app/scripts/phone_hardware.py <test id> [...]
It presses the test's button in TUMR's hardware sample, hosted by Mate. Prompts, fingerprint and
NFC are the owner's; meanwhile nothing on the screen is read: the result comes from the app's log.
"""
import json, os, sys, time

os.environ["MATE_PHONE"] = "1"
from poc01 import ours, tap
from poc07 import TESTS, find, results

out = os.path.join(os.path.dirname(__file__), "..", "results", "phone", "hardware.json")
done = json.load(open(out, encoding="utf-8")) if os.path.exists(out) else {}
for test, label in TESTS:
    if test not in sys.argv[1:]:
        continue
    for _ in range(30):  # a prompt of the last test may still be open
        if ours():
            break
        time.sleep(1)
    before = len([r for r in results() if r["test"] == test])
    tree, key = find(label)
    tap(tree, key)
    end, got = time.time() + 75, None
    while time.time() < end and not got:
        got = next((r for r in [r for r in results() if r["test"] == test][before:] if r["result"] != "started"), None)
        time.sleep(1)
    done[test] = got or {"test": test, "result": "no answer", "detail": ""}
    print(f"{test:22} {done[test]['result']:12} {done[test]['detail'][:150]}", flush=True)
    json.dump(done, open(out, "w", encoding="utf-8", newline="\n"), indent=1)
