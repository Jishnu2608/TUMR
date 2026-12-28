import assert from "node:assert/strict";
import test from "node:test";
import { mateTask } from "../mate";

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
