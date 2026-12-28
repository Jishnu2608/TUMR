import assert from "node:assert/strict";
import test from "node:test";
import { statusText } from "../status";

const run = { project: "D:\\apps\\Halden-Kotlin\\", package: "com.x", serial: "emulator-5554", route: "app" };

test("the status bar names the project and where it runs", () => {
  assert.equal(statusText({}).text, "$(device-mobile) Mobile: not running");
  assert.equal(statusText({ run, alive: true }).text, "$(device-mobile) Halden-Kotlin");
  assert.match(statusText({ run, alive: true }).tooltip, /Halden-Kotlin on the emulator/);
  assert.match(statusText({ run, alive: false }).text, /\(stopped\)$/);
  assert.match(statusText({ run: { ...run, route: "preview" } }).tooltip, /in TUMR Mate on the emulator/);
});

test("a build shows while it runs, a finished one does not", () => {
  assert.equal(statusText({ run, operation: { state: "building" } }).text, "$(loading~spin) Halden-Kotlin: building");
  assert.equal(statusText({ run: null, operation: { state: "waiting_for_device" } }).text, "$(loading~spin) Mobile: waiting for the device");
  assert.equal(statusText({ run, alive: true, operation: { state: "failed" } }).text, "$(device-mobile) Halden-Kotlin");
});

test("a phone shows its id, never anything else", () => {
  assert.match(statusText({ run: { ...run, serial: "d-0123456789ab" } }).tooltip, /your phone \(d-0123456789ab\)/);
  assert.ok(!statusText({ run: { ...run, serial: "SERIAL99" } }).tooltip.includes("SERIAL99"));
});
