import assert from "node:assert/strict";
import test from "node:test";
import { mateDevices, mateTask } from "../mate";

const PHONE = "d-0123456789ab";

test("the tab starts only its own three commands", () => {
  assert.deepEqual(mateTask({ action: "open", device: PHONE }), {
    title: "Open in TUMR Mate",
    args: ["mate", "start", "--device", PHONE],
    folder: true,
  });
  assert.deepEqual(mateTask({ action: "open" })?.args, ["mate", "start"]);
  assert.deepEqual(mateTask({ action: "install", device: PHONE })?.args, ["mate", "install", "--device", PHONE]);
  assert.deepEqual(mateTask({ action: "pair" })?.args, ["mate", "pair"]);
  assert.equal(mateTask({ action: "uninstall" }), undefined);
  assert.equal(mateTask({}), undefined);
});

test("nothing but a phone's id gets into the command", () => {
  for (const device of ["--yes", "d-0123456789ab & calc", "D-0123456789AB", "", 7, null]) {
    assert.equal(mateTask({ action: "open", device }), undefined, String(device));
  }
});

test("the choice of devices shows ready phones only, never a serial number", () => {
  const list = {
    registry: [
      { id: "d-000000000001", kind: "emulator", status: "authorised", model: "sdk" },
      { id: PHONE, kind: "usb", status: "authorised", model: "Pixel 9", serial: "SECRET" },
      { id: "d-ffffffffffff", kind: "usb", status: "unauthorized", model: "Other" },
    ],
  };
  const all = mateDevices(list);
  assert.deepEqual(all.map((d) => d.message), [{ action: "open" }, { action: "open", device: PHONE }, { action: "pair" }]);
  assert.ok(!JSON.stringify(all).includes("SECRET"));
  assert.equal(mateDevices(undefined).length, 2);
  for (const d of all) assert.ok(mateTask(d.message), d.label);
});
