import { dayText, euros, fabrics, legs, openDays, priceIn, shade, times, total } from '../src/shop';

test('the price counts cloth, legs and chairs', () => {
  expect(total(fabrics[0], legs[0], 1)).toBe(1387);
  expect(total(fabrics[2], legs[1], 2)).toBe((1580 + 70) * 2);
});

test('three cloths became dearer by 7.5 %, two cheaper by 11.5 %', () => {
  expect(fabrics.map(f => [f.id, priceIn(f)])).toEqual([
    ['clay', 1387],
    ['oat', 1248],
    ['moss', 1580],
    ['harbour', 1221],
    ['rose', 1451],
  ]);
});

test('the last visit is at nine in the evening', () => {
  expect(times).toEqual(['11:00', '14:00', '17:00', '21:00']);
});

test('euros read well', () => {
  expect(euros(990)).toBe('€990');
  expect(euros(12320)).toBe('€12,320');
});

test('the showroom is closed on Sunday and Monday', () => {
  // Saturday 26 December 2026
  const days = openDays(new Date(2026, 11, 26, 15), 6);
  expect(days.map(dayText)).toEqual(['Tue 29 Dec', 'Wed 30 Dec', 'Thu 31 Dec', 'Fri 1 Jan', 'Sat 2 Jan', 'Tue 5 Jan']);
});

test('colours get lighter and darker', () => {
  expect(shade('#808080', 1)).toBe('#ffffff');
  expect(shade('#808080', -0.5)).toBe('#404040');
});
