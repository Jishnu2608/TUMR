/** The QR code of the home page, 29 × 29, error correction M. A real one: a phone reads it. */
export const QR = `
11111110000000100001001111111
10000010111001000001101000001
10111010010000010010001011101
10111010001001001011001011101
10111010110011001001001011101
10000010000010111001101000001
11111110101010101010101111111
00000000010110010110000000000
10101010010100001111100010010
00111100110001011000101001001
00100011000110111100111000111
01101100011001101100010010010
10111011010110110100011001011
01111000111000110100101101001
10000110110011000000011101011
00000001000110010100100001010
00001011011010001101111101011
01011100011101011100111001101
10111110001000111000010100011
01111000111001101110100001010
10100011001100110100111110000
00000000100000110110100010111
11111110001011000101101011011
10000010011010010100100011000
10111010110000001110111110010
10111010000111011001100010100
10111010111100111101010111001
10000010001011001111110010010
11111110111111011010100111011`
  .trim()
  .split("\n");

/**
 * The six samples, in the order of Mate's own list (`images/mate/list.webp`, a real screen).
 * `file` is one the developer knows from such a project; `side`, `x` and `y` are the card's place
 * in the stage, in per cent.
 */
export const projects = [
  { name: "Expo", file: "app.json", side: "left", x: 3, y: 7 },
  { name: "React Native", file: "package.json", side: "right", x: 3, y: 3 },
  { name: "Flutter", file: "pubspec.yaml", side: "left", x: 0, y: 40 },
  { name: "Web", file: "index.html", side: "right", x: 0, y: 36 },
  { name: "Kotlin", file: "MainActivity.kt", side: "left", x: 6, y: 74 },
  { name: "Java", file: "MainActivity.java", side: "right", x: 2, y: 70 },
];

/** Measured in the screens (1080 × 2400), as shares of the screen. */
export const row = { top: (i: number) => (501 + 232 * i) / 2400, height: 199 / 2400, left: 66 / 1080, right: 67 / 1080 };
export const keys = { x: 924 / 1080, y: [1111, 1368, 1625, 1882, 2139].map((y) => y / 2400) };
export const KOTLIN = 4;

export const steps = [
  { title: "Scan once", body: "Scan the code on your PC and your phone is connected, over Wi-Fi or the cable." },
  { title: "Open any project", body: "Expo, React Native, Flutter, web, Kotlin and Java open from one list, without installing each one." },
  { title: "Save, and see it", body: "Change a line on your PC and save. The app on your phone follows." },
];
/** Where each step begins in the timeline, and where the last one ends. */
export const marks = [0, 3.3, 7.8, 11.2] as const;
export const filmEnd = 12;
