import assert from "node:assert/strict";
import { test } from "node:test";
import { phoneItems } from "../phones";

const list = {
  registry: [
    { id: "d-emulator0000", kind: "emulator", status: "authorised", model: "sdk_gphone64_x86_64", serial: "emulator-5554" },
    { id: "d-0123456789ab", kind: "usb", status: "unauthorized", model: "Pixel 8", serial: "••••1" },
    { id: "d-ba9876543210", kind: "usb", status: "authorised", model: "CPH2745", serial: "••••2" },
  ],
};

test("lists phones only, ready ones first, never by serial", () => {
  const items = phoneItems(list);
  assert.deepEqual(items.map((i) => i.id), ["d-ba9876543210", "d-0123456789ab"]);
  assert.ok(items[0].label.includes("CPH2745") && items[0].detail === undefined);
  assert.ok(items[1].detail?.includes("Allow USB debugging"));
  assert.ok(!JSON.stringify(items).includes("••••"));
});

test("an empty or odd answer gives no phones", () => {
  assert.deepEqual(phoneItems({}), []);
  assert.deepEqual(phoneItems(null), []);
});
