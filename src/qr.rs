const BLOCK_ECC: [usize; 40] = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28];
const BLOCKS: [usize; 40] = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49];

pub struct Code {
    pub size: usize,
    pub dark: Vec<bool>,
}

impl Code {
    fn set(&mut self, x: usize, y: usize, on: bool) {
        self.dark[y * self.size + x] = on;
    }
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
    pub fn svg(&self) -> String {
        let mut path = String::new();
        for y in 0..self.size {
            let mut x = 0;
            while x < self.size {
                let run = (x..self.size).take_while(|x| self.at(*x, y)).count();
                if run > 0 {
                    path += &format!("M{x} {y}h{run}v1h-{run}z");
                }
                x += run.max(1);
            }
        }
        let side = self.size + 8;
        format!("<svg viewBox=\"-4 -4 {side} {side}\" shape-rendering=\"crispEdges\"><path fill=\"#fff\" d=\"M-4 -4h{side}v{side}h-{side}z\"/><path fill=\"#000\" d=\"{path}\"/></svg>")
    }
    fn penalty(&self) -> usize {
        let n = self.size;
        let mut score = 0;
        for flip in [false, true] {
            let cell = |a: usize, b: usize| if flip { self.at(a, b) } else { self.at(b, a) };
            for a in 0..n {
                let (mut run, mut last) = (0, 0u32);
                for b in 0..n {
                    run = if b > 0 && cell(a, b) == cell(a, b - 1) { run + 1 } else { 1 };
                    score += match run { 5 => 3, 6.. => 1, _ => 0 };
                    last = (last << 1 | u32::from(cell(a, b))) & 0x7ff;
                    if b >= 10 && matches!(last, 0x5d0 | 0x05d) {
                        score += 40;
                    }
                }
            }
        }
        for y in 1..n {
            for x in 1..n {
                let c = self.at(x, y);
                if c == self.at(x - 1, y) && c == self.at(x, y - 1) && c == self.at(x - 1, y - 1) {
                    score += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        score + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
    }
}

fn free_bits(v: usize) -> usize {
    let mut bits = (16 * v + 128) * v + 64;
    if v >= 2 {
        let n = v / 7 + 2;
        bits -= (25 * n - 10) * n - 55;
        if v >= 7 {
            bits -= 36;
        }
    }
    bits
}

fn room(v: usize) -> usize {
    free_bits(v) / 8 - BLOCK_ECC[v - 1] * BLOCKS[v - 1]
}

fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() {
        z = z << 1 ^ if z & 0x80 != 0 { 0x1d } else { 0 };
        if b >> i & 1 == 1 {
            z ^= a;
        }
    }
    z
}

fn divisor(n: usize) -> Vec<u8> {
    let mut d = vec![0; n];
    d[n - 1] = 1;
    let mut root = 1;
    for _ in 0..n {
        for i in 0..n {
            d[i] = times(d[i], root) ^ d.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    d
}

fn remainder(data: &[u8], d: &[u8]) -> Vec<u8> {
    let mut r = vec![0; d.len()];
    for b in data {
        let f = b ^ r.remove(0);
        r.push(0);
        r.iter_mut().zip(d).for_each(|(r, d)| *r ^= times(*d, f));
    }
    r
}

fn words(text: &[u8], v: usize) -> Vec<u8> {
    let long = v >= 10;
    let mut bits: Vec<bool> = vec![];
    let mut push = |value: usize, n: usize| bits.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    push(4, 4);
    push(text.len(), if long { 16 } else { 8 });
    text.iter().for_each(|b| push(*b as usize, 8));
    push(0, 4);
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, on)| b | u8::from(*on) << (7 - i))).collect();
    let pad = [0xec, 0x11];
    let used = data.len();
    data.extend((0..room(v) - used).map(|i| pad[i % 2]));

    let (blocks, ecc) = (BLOCKS[v - 1], BLOCK_ECC[v - 1]);
    let (short, longer) = (data.len() / blocks, data.len() % blocks);
    let d = divisor(ecc);
    let mut parts = vec![];
    let mut from = 0;
    for b in 0..blocks {
        let n = short + usize::from(b >= blocks - longer);
        let part = &data[from..from + n];
        parts.push((part.to_vec(), remainder(part, &d)));
        from += n;
    }
    let mut out: Vec<u8> = (0..=short).flat_map(|i| parts.iter().filter_map(move |p| p.0.get(i).copied())).collect();
    out.extend((0..ecc).flat_map(|i| parts.iter().map(move |p| p.1[i])));
    out
}

fn frame(v: usize) -> (Code, Vec<bool>) {
    let n = 17 + 4 * v;
    let mut c = Code { size: n, dark: vec![false; n * n] };
    let mut fixed = vec![false; n * n];
    let mut put = |x: usize, y: usize, on: bool| {
        c.set(x, y, on);
        fixed[y * n + x] = true;
    };
    for i in 0..n {
        put(6, i, i % 2 == 0);
        put(i, 6, i % 2 == 0);
    }
    for (cx, cy) in [(3, 3), (n - 4, 3), (3, n - 4)] {
        for y in (cy + n - 4)..=(cy + n + 4) {
            for x in (cx + n - 4)..=(cx + n + 4) {
                let (x, y) = (x.wrapping_sub(n), y.wrapping_sub(n));
                if x < n && y < n {
                    let far = x.abs_diff(cx).max(y.abs_diff(cy));
                    put(x, y, far != 2 && far != 4);
                }
            }
        }
    }
    let marks: Vec<usize> = if v == 1 { vec![] } else {
        let k = v / 7 + 2;
        let step = if v == 32 { 26 } else { (v * 4 + k * 2 + 1) / (k * 2 - 2) * 2 };
        std::iter::once(6).chain((0..k - 1).rev().map(|i| n - 7 - i * step)).collect()
    };
    let last = marks.len().saturating_sub(1);
    for (i, cy) in marks.iter().enumerate() {
        for (j, cx) in marks.iter().enumerate() {
            if (i, j) != (0, 0) && (i, j) != (0, last) && (i, j) != (last, 0) {
                for y in cy - 2..=cy + 2 {
                    for x in cx - 2..=cx + 2 {
                        put(x, y, x.abs_diff(*cx).max(y.abs_diff(*cy)) != 1);
                    }
                }
            }
        }
    }
    if v >= 7 {
        let rem = (0..12).fold(v, |r, _| (r << 1) ^ ((r >> 11) * 0x1f25));
        let bits = v << 12 | rem;
        for i in 0..18 {
            let (a, b, on) = (n - 11 + i % 3, i / 3, bits >> i & 1 == 1);
            put(a, b, on);
            put(b, a, on);
        }
    }
    label(n, 0, &mut put);
    (c, fixed)
}

fn label(n: usize, mask: u8, put: &mut impl FnMut(usize, usize, bool)) {
    let data = mask as usize;
    let rem = (0..10).fold(data, |r, _| (r << 1) ^ ((r >> 9) * 0x537));
    let bits = (data << 10 | rem) ^ 0x5412;
    let on = |i: usize| bits >> i & 1 == 1;
    for i in 0..15 {
        let (x, y) = match i { 0..=5 => (8, i), 6 => (8, 7), 7 => (8, 8), 8 => (7, 8), _ => (14 - i, 8) };
        put(x, y, on(i));
        let (x, y) = if i < 8 { (n - 1 - i, 8) } else { (8, n - 15 + i) };
        put(x, y, on(i));
    }
    put(8, n - 8, true);
}

fn masked(mask: u8, x: usize, y: usize) -> bool {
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

pub fn with_mask(text: &str, mask: u8) -> Option<Code> {
    let v = (1..=40).find(|v| 4 + if *v >= 10 { 16 } else { 8 } + 8 * text.len() <= 8 * room(*v))?;
    let (mut c, fixed) = frame(v);
    let n = c.size;
    let data = words(text.as_bytes(), v);
    let mut at = 0;
    for (turn, right) in (1..n).rev().step_by(2).map(|r| if r <= 6 { r - 1 } else { r }).enumerate() {
        for step in 0..n {
            let y = if turn % 2 == 0 { n - 1 - step } else { step };
            for x in [right, right - 1] {
                if !fixed[y * n + x] {
                    let on = data.get(at / 8).is_some_and(|b| b >> (7 - at % 8) & 1 == 1);
                    c.set(x, y, on != masked(mask, x, y));
                    at += 1;
                }
            }
        }
    }
    label(n, mask, &mut |x, y, on| c.set(x, y, on));
    Some(c)
}

pub fn encode(text: &str) -> Option<Code> {
    (0..8).map(|m| with_mask(text, m)).collect::<Option<Vec<_>>>()?.into_iter().min_by_key(Code::penalty)
}
