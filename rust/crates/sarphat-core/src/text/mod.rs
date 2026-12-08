//! Burmese text: normalization (NFC, Zawgyi detection), word breaks and the
//! passage splitter.

pub mod normalize;
pub mod splitter;
pub mod words;
pub mod zawgyi;

pub use splitter::{
    make_segments, paragraphs_of, segment_params, split, split_spans, Segment, SegmentParams, SplitOptions,
};
pub use words::WordBreaks;
