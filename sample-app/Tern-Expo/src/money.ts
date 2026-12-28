export type Kind = 'Groceries' | 'Home' | 'Travel' | 'Eating out' | 'Income';
export type Payment = { id: number; who: string; kind: Kind; amount: number; day: number; note?: string };
export type Period = { id: string; name: string; days: number };

export const periods: Period[] = [
  { id: 'week', name: 'Week', days: 7 },
  { id: 'month', name: 'Month', days: 30 },
  { id: 'quarter', name: '3 months', days: 91 },
  { id: 'half', name: '6 months', days: 182 },
  { id: 'year', name: 'Year', days: 365 },
];

export const kinds: Kind[] = ['Groceries', 'Home', 'Travel', 'Eating out', 'Income'];

/** How many days ago a date was. */
export function daysSince(year: number, month: number, day: number, today = new Date()): number {
  return Math.round((new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime() - new Date(year, month - 1, day).getTime()) / 86400000);
}

/** Made up, like everything here. `day` counts back from today; amounts in cents. */
const payments: Payment[] = [
  { id: 11, who: 'Flight to London', kind: 'Travel', amount: -21840, day: daysSince(2026, 12, 24), note: 'One seat, hand luggage' },
  { id: 1, who: 'Harbour Market', kind: 'Groceries', amount: -4685, day: 0, note: 'Card, contactless' },
  { id: 2, who: 'Night train to Vienna', kind: 'Travel', amount: -11990, day: 1, note: 'Two seats, 14 January' },
  { id: 3, who: 'Studio Nord', kind: 'Income', amount: 285000, day: 2, note: 'Salary, December' },
  { id: 4, who: 'Café Linde', kind: 'Eating out', amount: -1840, day: 2, note: 'Card, contactless' },
  { id: 5, who: 'Rent', kind: 'Home', amount: -98000, day: 3, note: 'Standing order, every month' },
  { id: 6, who: 'Bakery Holt', kind: 'Groceries', amount: -720, day: 4 },
  { id: 7, who: 'City power', kind: 'Home', amount: -6432, day: 5, note: 'Meter read on the 20th' },
  { id: 8, who: 'Trattoria Mira', kind: 'Eating out', amount: -5260, day: 6, note: 'Shared with two friends' },
  { id: 9, who: 'Refund, Bikes & Co', kind: 'Income', amount: 4900, day: 8 },
  { id: 10, who: 'Tram pass', kind: 'Travel', amount: -4900, day: 9, note: 'Renews on the 19th' },
];

export const latest = payments.sort((a, b) => a.day - b.day);

export const BALANCE = 1284236;

/** The balance at the end of each day, oldest first: from today back, payment by payment. */
export function history(days: number): number[] {
  // the same year each time: a small generator instead of chance
  let n = 20261228;
  const next = () => (n = (n * 16807) % 2147483647) / 2147483647;
  const values = [BALANCE];
  for (let day = 0; day < days; day++) {
    const known = latest.filter(p => p.day === day);
    let moved = known.reduce((sum, p) => sum + p.amount, 0);
    const chance = next();
    if (day > 9) {
      moved = -Math.round(1500 + chance * chance * 15000);
      if (day % 30 === 2) moved += 285000;
      if (day % 30 === 3) moved -= 98000;
    }
    values.push(values[values.length - 1] - moved);
  }
  return values.reverse();
}

/** At most `count` values with the same first and last one, evenly spread. */
export function thin(values: number[], count: number): number[] {
  if (values.length <= count) return values;
  return Array.from({ length: count }, (_, i) => values[Math.round((i * (values.length - 1)) / (count - 1))]);
}

export function money(cents: number, sign = false): string {
  const whole = Math.floor(Math.abs(cents) / 100);
  const rest = String(Math.abs(cents) % 100).padStart(2, '0');
  const mark = cents < 0 ? '−' : sign ? '+' : '';
  return `${mark}€${String(whole).replace(/\B(?=(\d{3})+$)/g, ',')}.${rest}`;
}

/** What went out in the last seven days, without rent and power. */
export const spentThisWeek = (from = latest): number => -from.filter(p => p.day < 7 && p.amount < 0 && p.kind !== 'Home').reduce((sum, p) => sum + p.amount, 0);

const YEAR = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export function dayText(ago: number, today = new Date()): string {
  if (ago === 0) return 'Today';
  if (ago === 1) return 'Yesterday';
  const d = new Date(today.getFullYear(), today.getMonth(), today.getDate() - ago);
  return `${d.getDate()} ${YEAR[d.getMonth()]}`;
}
