import assert from 'node:assert/strict';
import { test } from 'node:test';

import { BALANCE, dayText, daysSince, history, latest, money, spentThisWeek, thin } from '../src/money.ts';

test('amounts read well', () => {
  assert.equal(money(1284236), '€12,842.36');
  assert.equal(money(-4685), '−€46.85');
  assert.equal(money(4900, true), '+€49.00');
});

test('the balance fits the payments', () => {
  const week = history(7);
  assert.equal(week.length, 8);
  assert.equal(week[7], BALANCE);
  const moved = latest.filter(p => p.day < 7).reduce((sum, p) => sum + p.amount, 0);
  assert.equal(week[0], BALANCE - moved);
  // the same past, however far one looks
  assert.deepEqual(history(365).slice(-31), history(30));
});

test('spent this week leaves out rent and power', () => {
  assert.equal(spentThisWeek(latest.filter(p => p.id !== 11)), 4685 + 11990 + 1840 + 720 + 5260);
});

test('a thinned line keeps its ends', () => {
  const t = thin(history(365), 56);
  assert.equal(t.length, 56);
  assert.equal(t[55], BALANCE);
  assert.equal(t[0], history(365)[0]);
});

test('days in words', () => {
  const today = new Date(2026, 11, 28);
  assert.equal(daysSince(2026, 12, 24, today), 4);
  assert.equal(dayText(daysSince(2026, 12, 24, today), today), '24 Dec');
  assert.equal(dayText(0, today), 'Today');
  assert.equal(dayText(29, today), '29 Nov');
});
