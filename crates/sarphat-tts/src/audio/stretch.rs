//! Speed change without pitch change: a literal port of `audiotsm.wsola` (mono).
//!
//! The Python player calls `wsola(channels=1, speed=rate)` and runs it over the
//! whole segment. This keeps audiotsm's streaming buffers (`CBuffer`,
//! `NormalizeBuffer`, `AnalysisSynthesisTSM`) as they are, with the same dtypes
//! (float32 buffers, float64 synthesis; the match search runs in float32, which
//! holds the input exactly and is about 3x faster), so the output matches it sample for sample
//! apart from float rounding.

const FRAME: usize = 1024;
const SYN_HOP: usize = FRAME / 2;
const TOLERANCE: usize = FRAME / 2;
const EPSILON: f64 = 0.0001;

/// `time_stretch` returns its input as it is.
pub fn is_identity(rate: f64) -> bool {
    (rate - 1.0).abs() < 1e-3
}

/// How many samples `time_stretch` makes from `n`.
pub fn stretched_len(n: usize, rate: f64) -> usize {
    if is_identity(rate) {
        n
    } else {
        (n as f64 / rate).round_ties_even() as usize
    }
}

/// `time_stretch`: WSOLA at `rate` (>1 is faster), trimmed or padded to `round(n / rate)`.
pub fn time_stretch(samples: &[f32], rate: f64) -> Vec<f32> {
    if is_identity(rate) || samples.is_empty() {
        return samples.to_vec();
    }
    // WSOLA loses about a frame at the end: pad, then trim to the exact length.
    let mut padded = Vec::with_capacity(samples.len() + 4096);
    padded.extend_from_slice(samples);
    padded.resize(samples.len() + 4096, 0.0);
    let mut out = Wsola::new(rate).run(&padded);
    out.resize(stretched_len(samples.len(), rate), 0.0);
    out
}

struct Reader<'a> {
    data: &'a [f32],
    pos: usize,
}

impl Reader<'_> {
    fn read(&mut self, buf: &mut [f32]) -> usize {
        let n = buf.len().min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        n
    }
    fn skip(&mut self, n: usize) -> usize {
        let n = n.min(self.data.len() - self.pos);
        self.pos += n;
        n
    }
    fn empty(&self) -> bool {
        self.pos >= self.data.len()
    }
}

/// audiotsm `CBuffer`, one channel.
struct CBuffer {
    data: Vec<f32>,
    max: usize,
    offset: usize,
    ready: usize,
    length: usize,
}

impl CBuffer {
    fn new(max: usize) -> Self {
        CBuffer { data: vec![0.0; max], max, offset: 0, ready: 0, length: 0 }
    }

    /// Indices `[offset, offset + n)` as up to two runs.
    fn runs(&self, start: usize, n: usize) -> [(usize, usize); 2] {
        let end = start + n;
        if end <= self.max {
            [(start, end), (0, 0)]
        } else {
            [(start, self.max), (0, end - self.max)]
        }
    }

    fn add(&mut self, buf: &[f64]) {
        let mut k = 0;
        for (a, b) in self.runs(self.offset, buf.len()) {
            for i in a..b {
                self.data[i] = (self.data[i] as f64 + buf[k]) as f32;
                k += 1;
            }
        }
    }

    fn divide(&mut self, arr: &[f64]) {
        let mut k = 0;
        for (a, b) in self.runs(self.offset, arr.len()) {
            for i in a..b {
                self.data[i] = (self.data[i] as f64 / arr[k]) as f32;
                k += 1;
            }
        }
    }

    fn peek(&self, buf: &mut [f32]) -> usize {
        let n = buf.len().min(self.ready);
        let mut k = 0;
        for (a, b) in self.runs(self.offset, n) {
            for i in a..b {
                buf[k] = self.data[i];
                k += 1;
            }
        }
        n
    }

    fn read_from(&mut self, reader: &mut Reader) -> usize {
        let start = (self.offset + self.length) % self.max;
        let mut n = 0;
        for (a, b) in self.runs(start, self.max - self.length) {
            n += reader.read(&mut self.data[a..b]);
        }
        self.length += n;
        self.ready = self.length;
        n
    }

    fn remaining_length(&self) -> usize {
        self.max - self.ready
    }

    fn remove(&mut self, n: usize) -> usize {
        let n = n.min(self.length);
        for (a, b) in self.runs(self.offset, n) {
            self.data[a..b].fill(0.0);
        }
        self.offset = (self.offset + n) % self.max;
        self.length -= n;
        self.ready = self.ready.saturating_sub(n);
        n
    }

    fn right_pad(&mut self, n: usize) {
        assert!(n <= self.max - self.length, "not enough space remaining in CBuffer");
        self.length += n;
    }

    fn set_ready(&mut self, n: usize) {
        assert!(self.ready + n <= self.length, "not enough samples to be marked as ready");
        self.ready += n;
    }

    fn write_zeros(&mut self, n: usize) {
        let n = n.min(self.max - self.length);
        let start = (self.offset + self.length) % self.max;
        for (a, b) in self.runs(start, n) {
            self.data[a..b].fill(0.0);
        }
        self.length += n;
        self.ready = self.length;
    }

    fn write_to(&mut self, out: &mut Vec<f32>) -> usize {
        let mut n = 0;
        for (a, b) in self.runs(self.offset, self.ready) {
            out.extend_from_slice(&self.data[a..b]);
            n += b - a;
        }
        self.remove(n);
        n
    }
}

/// audiotsm `NormalizeBuffer`.
struct NormalizeBuffer {
    data: Vec<f64>,
    offset: usize,
}

impl NormalizeBuffer {
    fn add(&mut self, w: &[f64]) {
        let len = self.data.len();
        for (k, v) in w.iter().enumerate() {
            self.data[(self.offset + k) % len] += v;
        }
    }
    fn remove(&mut self, n: usize) {
        let len = self.data.len();
        let n = n.min(len);
        for k in 0..n {
            self.data[(self.offset + k) % len] = 0.0;
        }
        self.offset = (self.offset + n) % len;
    }
    fn head(&self, n: usize) -> Vec<f64> {
        let len = self.data.len();
        (0..n).map(|k| self.data[(self.offset + k) % len]).collect()
    }
}

/// `AnalysisSynthesisTSM` with the `WSOLAConverter`.
struct Wsola {
    analysis_hop: usize,
    delta_before: usize,
    window: Vec<f64>,
    skip_input: usize,
    skip_output: usize,
    in_buf: CBuffer,
    frame: Vec<f32>,
    out_buf: CBuffer,
    norm: NormalizeBuffer,
    // WSOLAConverter state
    synthesis: Vec<f64>,
    natural: Vec<f32>,
    first: bool,
}

impl Wsola {
    fn new(speed: f64) -> Self {
        let delta_before = TOLERANCE;
        let delta_after = TOLERANCE + SYN_HOP;
        let span = FRAME + delta_before + delta_after;
        // audiotsm's periodic Hann window.
        let window =
            (0..FRAME).map(|t| 0.5 * (1.0 - (2.0 * std::f64::consts::PI * t as f64 / FRAME as f64).cos())).collect();
        let mut w = Wsola {
            analysis_hop: (SYN_HOP as f64 * speed) as usize,
            delta_before,
            window,
            skip_input: 0,
            skip_output: 0,
            in_buf: CBuffer::new(span),
            frame: vec![0.0; span],
            out_buf: CBuffer::new(FRAME),
            norm: NormalizeBuffer { data: vec![0.0; FRAME], offset: 0 },
            synthesis: vec![0.0; FRAME],
            natural: vec![0.0; FRAME],
            first: true,
        };
        w.clear();
        w
    }

    fn clear(&mut self) {
        self.in_buf.remove(self.in_buf.length);
        self.out_buf.remove(self.out_buf.length);
        self.out_buf.right_pad(FRAME);
        self.norm.remove(FRAME);
        self.in_buf.write_zeros(self.delta_before + FRAME / 2);
        self.skip_output = FRAME / 2;
        self.first = true;
    }

    fn convert_frame(&mut self) {
        let delta = if self.first {
            0
        } else {
            // np.argmax(np.correlate(frame[:-SYN_HOP], natural)): first maximum.
            let a = &self.frame[..self.frame.len() - SYN_HOP];
            let lags = a.len() - FRAME + 1;
            let mut best = (0, f32::NEG_INFINITY);
            for k in 0..lags {
                let c = dot(&a[k..k + FRAME], &self.natural);
                if c > best.1 {
                    best = (k, c);
                }
            }
            best.0
        };
        for ((s, f), w) in self.synthesis.iter_mut().zip(&self.frame[delta..delta + FRAME]).zip(&self.window) {
            *s = *f as f64 * w;
        }
        let d = delta + SYN_HOP;
        self.natural.copy_from_slice(&self.frame[d..d + FRAME]);
        self.first = false;
    }

    fn process_frame(&mut self) {
        self.in_buf.peek(&mut self.frame);
        self.in_buf.remove(self.analysis_hop);
        self.convert_frame();
        self.out_buf.add(&self.synthesis);
        // The normalize window is the synthesis window (no analysis window).
        self.norm.add(&self.window);
        let mut normalize = self.norm.head(SYN_HOP);
        for v in &mut normalize {
            if *v < EPSILON {
                *v = 1.0;
            }
        }
        self.out_buf.divide(&normalize);
        self.out_buf.set_ready(SYN_HOP);
        self.norm.remove(SYN_HOP);
    }

    fn read_from(&mut self, reader: &mut Reader) {
        let n = reader.skip(self.skip_input);
        self.skip_input -= n;
        if self.skip_input > 0 {
            return;
        }
        self.in_buf.read_from(reader);
        if self.in_buf.remaining_length() == 0 && self.out_buf.remaining_length() >= SYN_HOP {
            self.process_frame();
            let skipped = self.out_buf.remove(self.skip_output);
            self.out_buf.right_pad(skipped);
            self.skip_output -= skipped;
            self.skip_input = self.analysis_hop.saturating_sub(FRAME);
        }
    }

    fn write_to(&mut self, out: &mut Vec<f32>) -> bool {
        let n = self.out_buf.write_to(out);
        self.out_buf.right_pad(n);
        self.in_buf.remaining_length() > 0 && self.out_buf.ready == 0
    }

    fn flush_to(&mut self, out: &mut Vec<f32>) -> bool {
        self.out_buf.write_to(out);
        if self.out_buf.ready == 0 {
            self.clear();
            return true;
        }
        false
    }

    fn run(mut self, input: &[f32]) -> Vec<f32> {
        let mut reader = Reader { data: input, pos: 0 };
        let mut out =
            Vec::with_capacity((input.len() as f64 * SYN_HOP as f64 / self.analysis_hop as f64) as usize + FRAME);
        let mut finished = false;
        while !(finished && reader.empty()) {
            self.read_from(&mut reader);
            finished = self.write_to(&mut out);
        }
        while !self.flush_to(&mut out) {}
        out
    }
}

/// Dot product in sixteen lanes, which the compiler vectorizes; float order
/// differs from numpy's, so a near-tie in the correlation can pick a
/// neighbouring lag (still a valid WSOLA match).
fn dot(a: &[f32], b: &[f32]) -> f32 {
    const LANES: usize = 16;
    let mut acc = [0.0f32; LANES];
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let rest: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..LANES {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_length() {
        let x: Vec<f32> = (0..10_000).map(|i| (i as f32 * 0.05).sin()).collect();
        assert_eq!(time_stretch(&x, 1.0), x);
        assert_eq!(time_stretch(&x, 2.0).len(), 5000);
        assert_eq!(time_stretch(&x, 0.75).len(), 13_333);
        assert!(time_stretch(&[], 1.5).is_empty());
        for rate in [0.5, 0.85, 1.0, 1.35, 3.0] {
            assert_eq!(time_stretch(&x, rate).len(), stretched_len(x.len(), rate));
        }
    }
}
