//! Qwen2 byte-level BPE (vocab.json + merges.txt + the added tokens of
//! tokenizer_config.json), enough to encode Howard's prompts.

use std::collections::HashMap;
use std::path::Path;

use fancy_regex::Regex;

/// Qwen2's pre-tokenizer split.
const PATTERN: &str = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}{1,3}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+";

pub struct Bpe {
    vocab: HashMap<String, u32>,
    ranks: HashMap<(String, String), usize>,
    /// Added (special) tokens, longest first so a prefix never wins.
    added: Vec<(String, u32)>,
    split: Regex,
    byte_char: [char; 256],
}

/// GPT-2's byte → printable char table.
fn bytes_to_unicode() -> [char; 256] {
    let mut table = ['\0'; 256];
    let mut n = 0u32;
    for b in 0..256u32 {
        let printable = (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
        table[b as usize] = if printable {
            char::from_u32(b).unwrap()
        } else {
            n += 1;
            char::from_u32(255 + n).unwrap()
        };
    }
    table
}

impl Bpe {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{name}: {e}"));
        let vocab: HashMap<String, u32> = serde_json::from_str(&read("vocab.json")?).map_err(|e| e.to_string())?;
        let mut ranks = HashMap::new();
        for line in read("merges.txt")?.lines() {
            if line.starts_with("#version") || line.trim().is_empty() {
                continue;
            }
            if let Some((a, b)) = line.split_once(' ') {
                let rank = ranks.len();
                ranks.insert((a.to_string(), b.to_string()), rank);
            }
        }
        let mut added = Vec::new();
        if let Ok(cfg) = read("tokenizer_config.json") {
            let cfg: serde_json::Value = serde_json::from_str(&cfg).map_err(|e| e.to_string())?;
            if let Some(map) = cfg.get("added_tokens_decoder").and_then(|v| v.as_object()) {
                for (id, info) in map {
                    if let (Ok(id), Some(content)) = (id.parse::<u32>(), info.get("content").and_then(|c| c.as_str())) {
                        added.push((content.to_string(), id));
                    }
                }
            }
        }
        added.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Ok(Self { vocab, ranks, added, split: Regex::new(PATTERN).map_err(|e| e.to_string())?, byte_char: bytes_to_unicode() })
    }

    pub fn encode(&self, text: &str) -> Vec<u32> {
        let mut out = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            // The earliest added token in what is left, if any.
            let next = self
                .added
                .iter()
                .filter_map(|(tok, id)| rest.find(tok.as_str()).map(|at| (at, tok.len(), *id)))
                .min_by_key(|(at, len, _)| (*at, usize::MAX - *len));
            match next {
                Some((at, len, id)) => {
                    self.encode_plain(&rest[..at], &mut out);
                    out.push(id);
                    rest = &rest[at + len..];
                }
                None => {
                    self.encode_plain(rest, &mut out);
                    break;
                }
            }
        }
        out
    }

    fn encode_plain(&self, text: &str, out: &mut Vec<u32>) {
        for m in self.split.find_iter(text).flatten() {
            let word: String = m.as_str().bytes().map(|b| self.byte_char[b as usize]).collect();
            for piece in self.bpe(&word) {
                if let Some(id) = self.vocab.get(&piece) {
                    out.push(*id);
                }
            }
        }
    }

    fn bpe(&self, word: &str) -> Vec<String> {
        let mut parts: Vec<String> = word.chars().map(|c| c.to_string()).collect();
        while parts.len() > 1 {
            let best = (0..parts.len() - 1)
                .filter_map(|i| self.ranks.get(&(parts[i].clone(), parts[i + 1].clone())).map(|r| (*r, i)))
                .min();
            let Some((_, i)) = best else { break };
            let (a, b) = (parts[i].clone(), parts[i + 1].clone());
            // Merge every occurrence of this pair, left to right.
            let mut merged = Vec::with_capacity(parts.len());
            let mut j = 0;
            while j < parts.len() {
                if j + 1 < parts.len() && parts[j] == a && parts[j + 1] == b {
                    merged.push(format!("{a}{b}"));
                    j += 2;
                } else {
                    merged.push(std::mem::take(&mut parts[j]));
                    j += 1;
                }
            }
            parts = merged;
        }
        parts
    }
}
