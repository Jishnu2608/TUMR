export type Weave = 'boucle' | 'velvet' | 'rib' | 'plain';

export type Fabric = { id: string; name: string; about: string; color: string; room: string; weave: Weave; extra: number; change: number };
export type Legs = { id: string; name: string; color: string; extra: number };

/** Everything here is made up: a shop to try TUMR with. */
export const chair = { name: 'Alder', kind: 'Lounge chair', price: 1290, size: '82 × 78 × 80 cm' };

export const fabrics: Fabric[] = [
  { id: 'clay', name: 'Terracotta wool', about: 'Warm and matt, woven in one piece', color: '#D9775A', room: '#F4DFD5', weave: 'plain', extra: 0, change: 0.075 },
  { id: 'oat', name: 'Oat bouclé', about: 'Small loops, soft like a jumper', color: '#E6D5B8', room: '#EDE8DF', weave: 'boucle', extra: 120, change: -0.115 },
  { id: 'moss', name: 'Moss velvet', about: 'Short pile that catches the light', color: '#7D9365', room: '#DFE7D6', weave: 'velvet', extra: 180, change: 0.075 },
  { id: 'harbour', name: 'Harbour corduroy', about: 'Wide ribs, gets better with age', color: '#5B7FA6', room: '#D8E3EE', weave: 'rib', extra: 90, change: -0.115 },
  { id: 'rose', name: 'Rose linen', about: 'Light and dry to the touch', color: '#DE9AA3', room: '#F6E0E3', weave: 'plain', extra: 60, change: 0.075 },
];

export const legs: Legs[] = [
  { id: 'oak', name: 'Oak', color: '#C99A62', extra: 0 },
  { id: 'walnut', name: 'Walnut', color: '#7A4E33', extra: 70 },
  { id: 'black', name: 'Black ash', color: '#37322F', extra: 40 },
];

export const times = ['11:00', '14:00', '17:00', '21:00'];

/** One chair in this cloth, in whole euros: `change` is how much dearer or cheaper it has become. */
export const priceIn = (fabric: Fabric): number => Math.round((chair.price + fabric.extra) * (1 + fabric.change));

export const total = (fabric: Fabric, leg: Legs, count: number): number => (priceIn(fabric) + leg.extra) * count;

export const euros = (n: number): string => `€${String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ',')}`;

const WEEK = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const YEAR = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export const dayText = (d: Date): string => `${WEEK[d.getDay()]} ${d.getDate()} ${YEAR[d.getMonth()]}`;

/** The next days the showroom is open: Tuesday to Saturday, from tomorrow on. */
export function openDays(from: Date, count: number): Date[] {
  const days: Date[] = [];
  const day = new Date(from.getFullYear(), from.getMonth(), from.getDate());
  while (days.length < count) {
    day.setDate(day.getDate() + 1);
    if (day.getDay() >= 2) days.push(new Date(day));
  }
  return days;
}

/** Mixes a `#rrggbb` colour with black (`by` below 0) or white (above 0). */
export function shade(color: string, by: number): string {
  const to = by < 0 ? 0 : 255;
  const part = (i: number) => {
    const c = parseInt(color.slice(i, i + 2), 16);
    return Math.round(c + (to - c) * Math.min(1, Math.abs(by)))
      .toString(16)
      .padStart(2, '0');
  };
  return `#${part(1)}${part(3)}${part(5)}`;
}
