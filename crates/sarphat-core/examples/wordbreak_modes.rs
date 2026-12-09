//! Compare ICU4X word segmentation modes on Burmese.
use icu_segmenter::{options::WordBreakInvariantOptions, WordSegmenter};

fn words(seg: &icu_segmenter::WordSegmenterBorrowed<'static>, t: &str) -> String {
    let mut out = Vec::new();
    let mut last = 0;
    for b in seg.segment_str(t) {
        if b > last {
            out.push(&t[last..b]);
        }
        last = b;
    }
    out.join("|")
}

fn main() {
    let lstm = WordSegmenter::new_lstm(WordBreakInvariantOptions::default());
    let dict = WordSegmenter::new_dictionary(WordBreakInvariantOptions::default());
    for t in std::env::args().skip(1) {
        println!("lstm: {}\ndict: {}\n", words(&lstm, &t), words(&dict, &t));
    }
}
