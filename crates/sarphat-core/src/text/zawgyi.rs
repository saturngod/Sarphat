//! Zawgyi detector: a port of Google's `myanmartools` `ZawgyiDetector`
//! (Apache-2.0; model file and license in `data/`). A Markov model over
//! consecutive character pairs gives the log-likelihood ratio Zawgyi vs Unicode.
//!
//! Matches the Python package to floating-point precision, including its
//! character lookup: `bisect_left` over a character list that is *not* fully
//! sorted (Extended-A U+AA60… comes before Extended-B U+A9E0…), which leaves
//! some characters unfound. Those count as "foreign", exactly as in Python.

use std::sync::OnceLock;

static MODEL: &[u8] = include_bytes!("../../data/zawgyiUnicodeModel.dat");

struct Detector {
    chars: Vec<char>,
    size: usize,
    params: Vec<f32>,
}

fn ranges(ssv: i32) -> Vec<char> {
    let mut r: Vec<u32> =
        (0x1000..=0x103F).chain(0x104A..=0x109F).chain(0xAA60..=0xAA7F).chain(0xA9E0..=0xA9FF).collect();
    if ssv == 0 {
        r.extend(0x2000..=0x200B);
    }
    r.into_iter().filter_map(char::from_u32).collect()
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn i16(&mut self) -> i16 {
        i16::from_be_bytes(self.take(2).try_into().unwrap())
    }
    fn i32(&mut self) -> i32 {
        i32::from_be_bytes(self.take(4).try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_be_bytes(self.take(4).try_into().unwrap())
    }
}

fn load() -> Detector {
    let mut r = Reader(MODEL);
    assert_eq!(r.take(8), b"UZMODEL ", "invalid uzmodel_tag");
    let ssv = match r.i32() {
        1 => 0,
        2 => r.i32(),
        v => panic!("invalid uzmodel_version {v}"),
    };
    let chars = ranges(ssv);
    assert_eq!(r.take(8), b"BMARKOV ", "invalid bmarkov_tag");
    assert_eq!(r.i32(), 0, "invalid bmarkov_version");
    let size = r.i16() as usize;
    let mut params = vec![0f32; size * size];
    for i in 0..size {
        let count = r.i16() as usize;
        if count != 0 {
            let default = r.f32();
            params[i * size..(i + 1) * size].fill(default);
            for _ in 0..count {
                let index = r.i16() as usize;
                params[i * size + index] = r.f32();
            }
        }
    }
    params[0] = f32::NAN; // node 0 (foreign → foreign) is ignored
    Detector { chars, size, params }
}

impl Detector {
    /// Python `bisect_left` + equality check, over the same (partly unsorted) list.
    fn state(&self, c: Option<char>) -> usize {
        let Some(c) = c else { return 0 };
        let (mut lo, mut hi) = (0, self.chars.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.chars[mid] < c {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo < self.chars.len() && self.chars[lo] == c {
            lo + 1
        } else {
            0
        }
    }

    fn probability(&self, s: &str) -> f64 {
        let size = self.chars.len() + 1;
        debug_assert_eq!(size, self.size);
        let mut total = 0f64;
        let mut any = false;
        let mut prev = None;
        for c in s.chars().map(Some).chain(std::iter::once(None)) {
            let v = self.params[self.state(prev) * size + self.state(c)];
            if !v.is_nan() {
                total += v as f64;
                any = true;
            }
            prev = c;
        }
        if !any {
            return f64::NEG_INFINITY;
        }
        if total >= 0.0 {
            let z = (-total).exp();
            z / (z + 1.0)
        } else {
            1.0 / (1.0 + total.exp())
        }
    }
}

fn detector() -> &'static Detector {
    static D: OnceLock<Detector> = OnceLock::new();
    D.get_or_init(load)
}

/// Raw detector output (`ZawgyiDetector.get_zawgyi_probability`):
/// negative infinity when the text has no characters the model knows.
pub fn raw_probability(s: &str) -> f64 {
    detector().probability(s)
}
