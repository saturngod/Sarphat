"""Generate Nara frontend parity fixtures from the Python implementation.

    .venv/bin/python rust/tools/gen_nara_fixtures.py

Writes rust/crates/sarphat-tts/tests/fixtures/nara_frontend.json (splitter
corpus, sample EPUB paragraphs and hand-written edge cases) and, when local
book JSON from gen_parity_fixtures.py --extra-epub exists in rust/tools/out,
rust/tools/out/nara_books.json (local only, not committed).

Each case: text → verbalize, split_speech, g2p (phonemes + errors), and
to_phonemes in "spell" and "skip" mode (of the verbalized text, as the engine
runs it).
"""

import json
from pathlib import Path

from sarphat.tts.nara_frontend.g2p_my import g2p
from sarphat.tts.nara_frontend.latin import to_phonemes
from sarphat.tts.nara_frontend.my_numbers import verbalize
from sarphat.tts.nara_frontend.nara_frontend import LEX, MINED
from sarphat.tts.nara_onnx import split_speech

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "rust/crates/sarphat-tts/tests/fixtures/nara_frontend.json"
CORE_FIX = ROOT / "rust/crates/sarphat-core/tests/fixtures"

EDGE = [
    "၁၂၃", "1,234,567 ကျပ်", "၁,၂၃၄ ကျပ်", "3.14", "၃.၁၄ ဒသမ", "50%", "၅၀ %", "100 Ks", "100Ks", "5k", "5kg",
    "007", "12345678901", "ဝ၁", "၁၀ဝ", "ဝါ", "2024 ခုနှစ်", "1000Kyats", "၅ kyat", "၅ kyats.", "10 MMK", "250000",
    "100000", "123456789", "1,23,456", "12,3456", "0", "၀", "10.5k", "3 ,", "၁၀၊ ၂၀။",
    "Ko Aung Aung", "U Win Naing", "Ma May", "Daw Khin Mya", "Win", "May the force", "ကို Aung", "ကိုAung",
    "Thida ရဲ့", "U", "U.S.", "NLD", "USA နဲ့ UK", "ABCDEF", "BBC's", "hello world", "iPhone 15 Pro",
    "ကျွန်တော် Apple ကြိုက်တယ်။", "Mr. Smith-Jones's car.", "e.g. this", "rock’n’roll",
    "ဿ ၎င်း ၌ ၍ ၏", "အင်္ဂလိပ်", "ကမ္ဘာ", "သြော်", "သြ", "ဣ ဤ ဥ ဦ ဧ", "မင်္ဂလာပါ",
    "တစ်ယောက် တစ်ခု တစ်တစ်", "နှစ်နှစ်", "ကျွန်ုပ်", "ယောက်ျား", "ပညာ",
    "ပြော့်", "a​b", "﻿စာ", "  ", "", "။", "?!", "ကိုကို၊ မမ။ ဟုတ်လား?", "(စာ) \"ကိုး\" — ဆယ်…",
    "ဝက် ဝန် ဝတ်", "ညည ညီ", "ယယ ကယ် ကိုယ်", "လဟ ကဲ့ ကား", "ချောင်း သျှူး", "ငြိမ်း မြင်း ကြွက်",
    "ကြော် ဒေါ် ပေါ့", "သော်လည်း", "abc ကျပ် 5 Ks", "ABCDE", "AB", "A", "Ok", "OK", "x" * 3,
    "ကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကကက",
    "ဤစာအုပ်သည် အလွန်ရှည်လျားသော စာကြောင်းတစ်ကြောင်းဖြစ်ပြီး ၎င်းကို အပိုင်းပိုင်းခွဲရန် လိုအပ်ပါသည်၊ "
    "သို့သော် ဤနေရာတွင် ပုဒ်ဖြတ်ပုဒ်ရပ် မရှိသဖြင့် စာလုံးရေ နှစ်ရာကျော်သည်အထိ ဆက်လက်ရေးသားထားပါသည်၊ "
    "ထို့ကြောင့် Nara ၏ ကိုယ်ပိုင် ခွဲခြမ်းစနစ်က နေရာလွတ်တွင် ဖြတ်ရမည် ဖြစ်ပါသည်။ ပြီးပါပြီ။",
]


def case(text: str) -> dict:
    v = verbalize(text)
    phon, errors = g2p(text, LEX, MINED)
    return {
        "text": text,
        "verbalized": v,
        "pieces": split_speech(v),
        "g2p": phon,
        "errors": errors,
        "spell": to_phonemes(v, "spell"),
        "skip": to_phonemes(v, "skip"),
    }


def paragraphs_of_book(path: Path) -> list[str]:
    d = json.loads(path.read_text(encoding="utf-8"))
    return [p for ch in d["chapters"] for p in ch["text"].splitlines() if p.strip()]


def main() -> None:
    texts = list(EDGE)
    texts += [l for l in (ROOT / "tests/fixtures/splitter_corpus.txt").read_text(encoding="utf-8").splitlines() if l.strip()]
    for name in ("epub_sample.json", "epub_epub2.json", "epub_epub3.json"):
        texts += paragraphs_of_book(CORE_FIX / name)
    seen, uniq = set(), []
    for t in texts:
        if t not in seen:
            seen.add(t)
            uniq.append(t)
    OUT.write_text(json.dumps([case(t) for t in uniq], ensure_ascii=False, indent=0), encoding="utf-8")
    print(f"{len(uniq)} cases → {OUT}")
    books = sorted((ROOT / "rust/tools/out").glob("[0-9a-f]*.json"))
    if books:
        local = []
        for b in books:
            local += paragraphs_of_book(b)
        local = list(dict.fromkeys(local))
        out = ROOT / "rust/tools/out/nara_books.json"
        out.write_text(json.dumps([case(t) for t in local], ensure_ascii=False), encoding="utf-8")
        print(f"{len(local)} local book cases → {out}")


if __name__ == "__main__":
    main()
