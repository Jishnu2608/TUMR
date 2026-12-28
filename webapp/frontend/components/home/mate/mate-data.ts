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
 * The seven samples, in the order of Mate's own list (`images/mate/list.webp`, a real screen).
 * `shot` is the app's own screen (`images/apps`), `tint` its colour on the way into the list.
 * `at` is the card's place in the stage, in per cent from its side: on a wide page, and on a phone.
 */
export const projects = [
  { name: "Maison Vale", kind: "React Native", shot: "maison-vale", tint: "#e08a6d", side: "left", at: [16, 29], small: [0, 20] },
  { name: "Tern", kind: "Expo", shot: "tern", tint: "#cfd8e6", side: "right", at: [16, 0], small: [0, 13] },
  { name: "Pois", kind: "Web", shot: "pois", tint: "#e5383b", side: "left", at: [0, 4], small: [0, 45] },
  { name: "Orrin", kind: "Flutter", shot: "orrin", tint: "#f2c14e", side: "right", at: [0, 12], small: [0, 36] },
  { name: "Alba", kind: "Java", shot: "alba", tint: "#d9b565", side: "left", at: [0, 55], small: [0, 70] },
  { name: "Halden", kind: "Kotlin", shot: "halden", tint: "#9fc4e8", side: "right", at: [16, 47], small: [0, 59] },
  { name: "Hardware Scan", kind: "Kotlin", shot: "hardware-scan", tint: "#8fd3a5", side: "right", at: [0, 60], small: [0, 82] },
] as const;

/** Measured in the list (1080 × 2400), as shares of the screen. */
export const row = { top: (i: number) => (481 + 222 * i) / 2400, height: 190 / 2400, left: 63 / 1080, right: 63 / 1080 };
/** The project that opens, and where its new cloth begins to spread: the middle of the chair. */
export const OPENS = 0;
export const chair = { x: 0.5, y: 0.27 };

export const steps = [
  { title: "Scan once", body: "Scan the code on your PC and your phone is connected, over Wi-Fi or the cable." },
  { title: "Open any project", body: "Expo, React Native, Flutter, web, Kotlin and Java open from one list, without installing each one." },
  { title: "Save, and see it", body: "Change a line on your PC and save. The app on your phone follows." },
];
/** Where each step begins in the timeline, and where the last one ends. */
export const marks = [0, 3.3, 7.8, 11.2] as const;
export const filmEnd = 12;
