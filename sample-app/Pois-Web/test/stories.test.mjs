import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { test } from "node:test";

import { after, minutes, stories } from "../stories.js";

test("every story has its parts", () => {
  assert.equal(new Set(stories.map((s) => s.id)).size, stories.length);
  for (const s of stories) {
    assert.ok(s.title && s.lead && s.by && s.alt && (s.img === null || existsSync(new URL(`../${s.img}`, import.meta.url))), s.id);
    assert.ok(s.text.length >= 3, s.id);
  }
});

test("the last story leads back to the first", () => {
  assert.equal(after(stories.at(-1).id), stories[0]);
  assert.equal(after(stories[0].id), stories[1]);
});

test("reading takes at least a minute", () => {
  assert.ok(stories.every((s) => minutes(s) >= 1 && minutes(s) <= 3));
  assert.equal(minutes({ text: ["word"] }), 1);
});
