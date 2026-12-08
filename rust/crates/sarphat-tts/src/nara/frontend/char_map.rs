//! Phoneme syllables (`k-w-a-˧`) → Nara's model characters (`char_map.py`).

use super::{
    g2p::{T_CREAKY, T_HIGH, T_MID},
    tables::{CHAR, RHYME_SPLIT},
};

pub(crate) fn char_of(k: &str) -> Option<&'static str> {
    CHAR.iter().find(|(c, _)| *c == k).map(|(_, v)| *v)
}

pub(crate) fn rhyme_split(k: &str) -> Option<&'static [&'static str]> {
    RHYME_SPLIT.iter().find(|(c, _)| *c == k).map(|(_, v)| *v)
}

/// `None` where Python raises KeyError (or IndexError on an empty core).
pub fn syl_to_chars(syl: &str) -> Option<String> {
    let parts: Vec<&str> = syl.split('-').collect();
    let last = *parts.last()?;
    let tone = [T_MID, T_HIGH, T_CREAKY].contains(&last).then_some(last);
    let core = if tone.is_some() { &parts[..parts.len() - 1] } else { &parts[..] };
    let (onset, rhyme) = (*core.first()?, *core.last()?);
    let meds = if core.len() > 2 { &core[1..core.len() - 1] } else { &[][..] };
    let mut out = String::from(char_of(onset)?);
    for m in meds {
        out.push_str(char_of(m)?);
    }
    for c in rhyme_split(rhyme)? {
        out.push_str(char_of(c).unwrap_or(c));
    }
    if let Some(t) = tone {
        out.push_str(char_of(t)?);
    }
    Some(out)
}
