//! MATE-082: a QR code (ISO/IEC 18004) for an address: bytes, error correction M, versions 1 to 10
//! (up to 213 bytes). Written here because it is small, and what a phone opens should not depend
//! on another library.

/// Error correction code words per block and number of blocks, level M, versions 1 to 10.
const EC_PER_BLOCK: [usize; 10] = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS: [usize; 10] = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5];
/// All code words of a version.
const TOTAL: [usize; 10] = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346];
/// Centres of the small alignment squares.
const ALIGN: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

/// The dark squares of a code, without the empty border it needs (four squares wide).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qr {
    size: usize,
    dark: Vec<bool>,
}

struct Draft {
    size: usize,
    dark: Vec<bool>,
    /// Squares with a fixed meaning: no data, never masked.
    fixed: Vec<bool>,
}

impl Draft {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.fixed[i] = true;
    }
}

impl Qr {
    /// The code for `text`; `None` when it is longer than 213 bytes.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let version = (1..=10).find(|v| bytes.len() <= room(*v))?;
        let words = interleave(&data_words(bytes, version), version);
        let mut best: Option<(u32, Self)> = None;
        for mask in 0..8 {
            let code = draw(&words, version, mask);
            let p = penalty(&code);
            if best.as_ref().is_none_or(|(b, _)| p < *b) {
                best = Some((p, code));
            }
        }
        best.map(|(_, q)| q)
    }

    /// Squares per side.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    #[must_use]
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    /// One string per row, `1` for a dark square: for the Desktop app.
    #[must_use]
    pub fn rows(&self) -> Vec<String> {
        (0..self.size)
            .map(|y| {
                (0..self.size)
                    .map(|x| if self.dark(x, y) { '1' } else { '0' })
                    .collect()
            })
            .collect()
    }

    /// For a terminal: two rows per line, black on white whatever the terminal's colours are,
    /// with the empty border.
    #[must_use]
    pub fn terminal(&self) -> String {
        const BORDER: usize = 4;
        let n = self.size + 2 * BORDER;
        let at = |x: usize, y: usize| {
            x >= BORDER
                && y >= BORDER
                && x < BORDER + self.size
                && y < BORDER + self.size
                && self.dark(x - BORDER, y - BORDER)
        };
        let mut out = String::new();
        for y in (0..n).step_by(2) {
            out.push_str("\u{1b}[30;107m");
            for x in 0..n {
                out.push(match (at(x, y), at(x, y + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                });
            }
            out.push_str("\u{1b}[0m\n");
        }
        out
    }
}

/// Code words for data (the rest corrects errors).
fn data_len(version: usize) -> usize {
    TOTAL[version - 1] - EC_PER_BLOCK[version - 1] * BLOCKS[version - 1]
}

/// Bytes of text that fit: the kind of data and its length come first.
fn room(version: usize) -> usize {
    data_len(version) - if version < 10 { 2 } else { 3 }
}

fn data_words(text: &[u8], version: usize) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut put = |value: usize, n: usize| bits.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    put(0b0100, 4); // bytes
    put(text.len(), if version < 10 { 8 } else { 16 });
    for b in text {
        put(usize::from(*b), 8);
    }
    let all = data_len(version) * 8;
    let end = (all - bits.len()).min(4);
    bits.extend(std::iter::repeat_n(false, end));
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut words: Vec<u8> = bits
        .chunks(8)
        .map(|c| c.iter().fold(0, |a, b| a << 1 | u8::from(*b)))
        .collect();
    for pad in [0xEC, 0x11].iter().cycle() {
        if words.len() == data_len(version) {
            break;
        }
        words.push(*pad);
    }
    words
}

/// Multiplication in GF(256) with the polynomial of QR codes.
fn mul(a: u8, b: u8) -> u8 {
    let mut r: u16 = 0;
    for i in (0..8).rev() {
        r = (r << 1) ^ ((r >> 7) * 0x11D);
        r ^= u16::from(b >> i & 1) * u16::from(a);
    }
    r.to_le_bytes()[0]
}

/// The error correction words of one block.
fn correction(data: &[u8], n: usize) -> Vec<u8> {
    let mut divisor = vec![0u8; n];
    divisor[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for i in 0..n {
            divisor[i] = mul(divisor[i], root) ^ divisor.get(i + 1).copied().unwrap_or(0);
        }
        root = mul(root, 2);
    }
    let mut rest = vec![0u8; n];
    for b in data {
        let factor = b ^ rest.remove(0);
        rest.push(0);
        for (r, d) in rest.iter_mut().zip(&divisor) {
            *r ^= mul(*d, factor);
        }
    }
    rest
}

/// The blocks of a version, the longer ones last.
fn blocks(data: &[u8], version: usize) -> Vec<&[u8]> {
    let n = BLOCKS[version - 1];
    let short = data.len() / n;
    let long = data.len() % n;
    let mut rest = data;
    (0..n)
        .map(|i| {
            let (a, b) = rest.split_at(short + usize::from(i >= n - long));
            rest = b;
            a
        })
        .collect()
}

fn interleave(data: &[u8], version: usize) -> Vec<u8> {
    let parts = blocks(data, version);
    let ec: Vec<Vec<u8>> = parts
        .iter()
        .map(|p| correction(p, EC_PER_BLOCK[version - 1]))
        .collect();
    let longest = parts.iter().map(|p| p.len()).max().unwrap_or(0);
    let mut out = Vec::with_capacity(TOTAL[version - 1]);
    for i in 0..longest {
        out.extend(parts.iter().filter_map(|p| p.get(i)));
    }
    for i in 0..EC_PER_BLOCK[version - 1] {
        out.extend(ec.iter().map(|e| e[i]));
    }
    out
}

fn fixed_parts(version: usize) -> Draft {
    let size = 17 + 4 * version;
    let mut d = Draft {
        size,
        dark: vec![false; size * size],
        fixed: vec![false; size * size],
    };
    for i in 0..size {
        d.set(6, i, i % 2 == 0);
        d.set(i, 6, i % 2 == 0);
    }
    // the three big squares, with their light border
    for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
        for y in 0..size {
            for x in 0..size {
                let far = x.abs_diff(cx).max(y.abs_diff(cy));
                if far <= 4 {
                    d.set(x, y, far != 2 && far != 4);
                }
            }
        }
    }
    let centres = ALIGN[version - 1];
    let last = centres.len().saturating_sub(1);
    for (i, cx) in centres.iter().enumerate() {
        for (j, cy) in centres.iter().enumerate() {
            if (i, j) == (0, 0) || (i, j) == (0, last) || (i, j) == (last, 0) {
                continue;
            }
            for y in cy - 2..=cy + 2 {
                for x in cx - 2..=cx + 2 {
                    d.set(x, y, x.abs_diff(*cx).max(y.abs_diff(*cy)) != 1);
                }
            }
        }
    }
    if version >= 7 {
        let mut rest = version;
        for _ in 0..12 {
            rest = (rest << 1) ^ ((rest >> 11) * 0x1F25);
        }
        let bits = version << 12 | rest;
        for i in 0..18 {
            let (a, b) = (size - 11 + i % 3, i / 3);
            d.set(a, b, bits >> i & 1 == 1);
            d.set(b, a, bits >> i & 1 == 1);
        }
    }
    format_bits(&mut d, 0); // their places are taken
    d
}

/// Level M and the mask, twice.
fn format_bits(d: &mut Draft, mask: usize) {
    let mut rest = mask; // level M is 00
    for _ in 0..10 {
        rest = (rest << 1) ^ ((rest >> 9) * 0x537);
    }
    let bits = (mask << 10 | rest) ^ 0x5412;
    let bit = |i: usize| bits >> i & 1 == 1;
    let n = d.size;
    for i in 0..6 {
        d.set(8, i, bit(i));
    }
    d.set(8, 7, bit(6));
    d.set(8, 8, bit(7));
    d.set(7, 8, bit(8));
    for i in 9..15 {
        d.set(14 - i, 8, bit(i));
    }
    for i in 0..8 {
        d.set(n - 1 - i, 8, bit(i));
    }
    for i in 8..15 {
        d.set(8, n - 15 + i, bit(i));
    }
    d.set(8, n - 8, true);
}

/// The eight patterns, as the standard writes them.
#[allow(clippy::manual_is_multiple_of)]
fn masked(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}

/// The squares that hold data, in reading order: up and down in columns two wide.
fn places(d: &Draft) -> Vec<(usize, usize)> {
    let n = d.size;
    let mut out = Vec::new();
    let mut right = n - 1;
    let mut up = true;
    loop {
        for i in 0..n {
            let y = if up { n - 1 - i } else { i };
            for x in [right, right - 1] {
                if !d.fixed[y * n + x] {
                    out.push((x, y));
                }
            }
        }
        up = !up;
        // the timing column is left out
        right = match right {
            8 => 5,
            0..=2 => return out,
            r => r - 2,
        };
    }
}

fn draw(words: &[u8], version: usize, mask: usize) -> Qr {
    let mut d = fixed_parts(version);
    for (i, (x, y)) in places(&d).into_iter().enumerate() {
        let bit = words.get(i / 8).is_some_and(|w| w >> (7 - i % 8) & 1 == 1);
        d.dark[y * d.size + x] = bit != masked(mask, x, y);
    }
    format_bits(&mut d, mask);
    Qr {
        size: d.size,
        dark: d.dark,
    }
}

/// How hard a code is to read: long runs, blocks, look-alikes of the big squares, too much of one
/// colour. The mask with the lowest value is used.
fn penalty(q: &Qr) -> u32 {
    const LIKE: [bool; 7] = [true, false, true, true, true, false, true];
    let n = q.size;
    let mut sum = 0;
    for along in 0..n {
        for turned in [false, true] {
            let line: Vec<bool> = (0..n)
                .map(|i| {
                    if turned {
                        q.dark(along, i)
                    } else {
                        q.dark(i, along)
                    }
                })
                .collect();
            for run in line.chunk_by(|a, b| a == b) {
                if run.len() >= 5 {
                    sum += u32::try_from(run.len()).unwrap_or(0) - 2;
                }
            }
            for i in 0..=n - 7 {
                if line[i..i + 7] == LIKE {
                    let light =
                        |a: usize, b: usize| (a..b).all(|k| !line.get(k).copied().unwrap_or(false));
                    if (i >= 4 && light(i - 4, i)) || (i + 11 <= n && light(i + 7, i + 11)) {
                        sum += 40;
                    }
                }
            }
        }
    }
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let c = q.dark(x, y);
            if c == q.dark(x + 1, y) && c == q.dark(x, y + 1) && c == q.dark(x + 1, y + 1) {
                sum += 3;
            }
        }
    }
    let dark = q.dark.iter().filter(|d| **d).count() * 100 / (n * n);
    sum + u32::try_from(dark.abs_diff(50) / 5 * 10).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a code back as a phone does, and checks every block's error correction.
    fn read(q: &Qr) -> String {
        let version = (q.size - 17) / 4;
        let d = fixed_parts(version);
        // the format next to the first big square
        let mut bits = 0;
        for (i, (x, y)) in (0..6)
            .map(|i| (8, i))
            .chain([(8, 7), (8, 8), (7, 8)])
            .chain((9..15).map(|i| (14 - i, 8)))
            .enumerate()
        {
            bits |= usize::from(q.dark(x, y)) << i;
        }
        let format = (bits ^ 0x5412) >> 10;
        assert_eq!(format >> 3, 0, "level M");
        let mask = format & 7;
        let squares: Vec<bool> = places(&d)
            .into_iter()
            .map(|(x, y)| q.dark(x, y) != masked(mask, x, y))
            .collect();
        let words: Vec<u8> = squares
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| c.iter().fold(0u8, |a, b| a << 1 | u8::from(*b)))
            .collect();
        assert_eq!(words.len(), TOTAL[version - 1]);
        // undo the interleaving: the data of block i, then its correction
        let empty = vec![0u8; data_len(version)];
        let shape: Vec<usize> = blocks(&empty, version).iter().map(|b| b.len()).collect();
        let mut parts: Vec<Vec<u8>> = vec![Vec::new(); shape.len()];
        let mut it = words.iter();
        for i in 0..*shape.iter().max().unwrap() {
            for (p, len) in parts.iter_mut().zip(&shape) {
                if i < *len {
                    p.push(*it.next().unwrap());
                }
            }
        }
        let mut data: Vec<u8> = Vec::new();
        for p in &parts {
            data.extend(p);
        }
        for _ in 0..EC_PER_BLOCK[version - 1] {
            for p in &mut parts {
                p.push(*it.next().unwrap());
            }
        }
        for p in &parts {
            // a valid block is zero at every root of the divisor
            let mut root = 1;
            for _ in 0..EC_PER_BLOCK[version - 1] {
                assert_eq!(p.iter().fold(0, |a, b| mul(a, root) ^ b), 0);
                root = mul(root, 2);
            }
        }
        assert_eq!(data[0] >> 4, 0b0100, "bytes");
        let mut stream = data.iter().flat_map(|b| [b >> 4, b & 15]).skip(1);
        let mut take =
            |n: usize| (0..n).fold(0usize, |a, _| a << 4 | usize::from(stream.next().unwrap()));
        let len = take(if version < 10 { 2 } else { 4 });
        let text = (0..len).map(|_| u8::try_from(take(2)).unwrap()).collect();
        String::from_utf8(text).unwrap()
    }

    #[test]
    fn every_length_reads_back() {
        for n in [1, 14, 15, 26, 42, 62, 84, 106, 122, 152, 180, 213] {
            let text: String = "https://github.com/a/b?c=1&"
                .chars()
                .cycle()
                .take(n)
                .collect();
            let q = Qr::new(&text).unwrap();
            assert_eq!(read(&q), text, "{n} bytes");
        }
        assert_eq!(Qr::new(&"x".repeat(214)), None);
    }

    /// Made with another library (python-qrcode 8.2), one per mask: the choice of the mask is free.
    #[test]
    fn another_library_makes_the_same_code() {
        let theirs = [
            "111111100010001111111 100000101101101000001 101110100000001011101 101110100111101011101 101110101110101011101 100000100100101000001 111111101010101111111 000000000101100000000 101010100111000010010 000011001000001110001 101110111010110010111 110010001100000010010 100000111010110101000 000000001001011110011 111111100101001010111 100000100101110110001 101110101101000001000 101110100101001011010 101110101010100010101 100000100100000010010 111111101010010011011",
            "111111101111001111111 100000100000101000001 101110101101001011101 101110100010101011101 101110100011101011101 100000101001101000001 111111101010101111111 000000000000100000000 101000110010000100101 010110011101011011011 111011101111100111101 100111011001010111000 110101101111100000010 000000001100001011001 111111101000011111101 100000100000100011011 101110100000010100010 101110100000011110000 101110101111110111111 100000100001010111000 111111101111000110001",
            "111111100100001111111 100000100100001000001 101110101110001011101 101110101110001011101 101110101000101011101 100000101101001000001 111111101010101111111 000000001100000000000 101111100001001111100 110010011001111111111 100000110100111100110 000011011101110011100 101110110100111011001 000000001000101111101 111111100011000100110 100000101100000111111 101110101011001111001 101110101100111010100 101110101100101100100 100000100101110011100 111111101100011101010",
            "111111101100001111111 100000101001101000001 101110100000101011101 101110101110001011101 101110100101001011101 100000100011101000001 111111101010101111111 000000001001100000000 101101110111101001011 110010011001111111111 001101111001010001011 110101001011000101010 101110110100111011001 000000001101000010000 111111101101110010000 100000101100000111111 101110100110100010100 101110101010001100010 101110101100101100100 100000100000011110001 111111101010101011100",
            "111111101000001111111 100000100000001000001 101110100101101011101 101110101101101011101 101110101100101011101 100000101001001000001 111111101010101111111 000000001111100000000 100010111101011111001 101110000101100011100 000011110111011111010 100000011110010000000 110010101000100111010 000000001100110011110 111111101000100111010 100000100111100100011 101110101111010011010 101110100000100110111 101110100111001111000 100000100110010000000 111111101000000001001",
            "111111100111001111111 100000101000001000001 101110101110001011101 101110101000001011101 101110100000101011101 100000100001001000001 111111101010101111111 000000001000000000000 100000101001011001110 111100010111110001110 100000110100111100110 000111011001110111100 110101101111100000010 000000001100101011101 111111100011000100110 100000100010001001110 101110100011001111001 101110100000111110100 101110100111110111111 100000100001110111100 111111101100011101010",
            "111111101111001111111 100000101000001000001 101110101100001011101 101110100000001011101 101110101001101011101 100000100010001000001 111111101010101111111 000000000000000000000 100111111011010010111 111100010111110001110 101001111101110101111 000100011010110100100 110101101111100000010 000000001100110011110 111111101001010110100 100000101010001001110 101110101010000110000 101110101011111101100 101110100111110111111 100000100001101111111 111111101110001111000",
            "111111100010001111111 100000100111101000001 101110100001001011101 101110100111101011101 101110100100101011101 100000101101101000001 111111101010101111111 000000000111100000000 100101101110010100000 000011001000001110001 111100101000100000101 111011000101001011011 100000111010110101000 000000001011001100001 111111100100000011110 100000101101110110001 101110100111010011010 101110101100000010011 101110100010100010101 100000100110010000000 111111101011011010010",
        ];
        let mine = Qr::new("https://x.y").unwrap().rows().join(" ");
        assert!(theirs.contains(&mine.as_str()), "{mine}");
    }

    /// The error correction of the standard's own example (version 1-M, "01234567").
    #[test]
    fn the_standards_example_has_these_correction_words() {
        let data = [
            0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11,
        ];
        assert_eq!(
            correction(&data, 10),
            [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]
        );
    }

    #[test]
    fn the_terminal_picture_keeps_its_border_and_colours() {
        let q = Qr::new("https://x.y").unwrap();
        let t = q.terminal();
        let first = t.lines().next().unwrap();
        assert!(first.starts_with("\u{1b}[30;107m") && first.ends_with("\u{1b}[0m"));
        assert!(!first.contains('█') && !first.contains('▀') && !first.contains('▄'));
        assert_eq!(t.lines().count(), (q.size() + 8).div_ceil(2));
    }
}
