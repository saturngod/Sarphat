"""`python -m sarphat` — launches the app; subcommands for scripting:

  sarphat models list
  sarphat models download nara-mini-v1 [--backend onnx] [--voices shoon,thazin] [--quant Q8_0]
  sarphat models remove howard-0.6b [--backend gguf]
  sarphat speak "…" --model nara-mini-v1 --voice shoon -o out.wav
  sarphat export book.epub --chapters 1-3|all --out dir/ [--single-file] [--both]
  sarphat split "…" [--model nara-mini-v1]
"""

from __future__ import annotations

import argparse
import sys
import threading
from pathlib import Path


def _human(n: float) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1000 or unit == "GB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1000
    return str(n)


def parse_chapters(spec: str, count: int) -> list[int]:
    if spec in ("all", ""):
        return list(range(count))
    out: set[int] = set()
    for part in spec.split(","):
        if "-" in part:
            a, b = part.split("-", 1)
            out.update(range(int(a) - 1, int(b)))
        else:
            out.add(int(part) - 1)
    return sorted(c for c in out if 0 <= c < count)


def cmd_models(args) -> int:
    from .tts import catalog, download

    if args.action == "list":
        for spec in catalog.MODELS.values():
            print(f"{spec.id:15} {spec.display_name} — {spec.description} [{spec.license}]")
            for b, bf in spec.backends.items():
                ok, why = catalog.backend_available(b)
                inst = download.installed_groups(spec, b) if bf.groups else []
                state = "installed" if download.is_installed(spec, b) else "not installed"
                print(f"   {b:5} {_human(bf.size())} {state}{' ' + ','.join(inst) if inst else ''}"
                      f"{'' if ok else '  (unavailable: ' + why + ')'}")
        print(f"Disk used: {_human(download.disk_usage())}")
        return 0
    spec = catalog.get(args.model)
    if args.action == "remove":
        download.remove(spec.id, args.backend)
        print(f"Removed {spec.display_name}{' ' + args.backend if args.backend else ''}.")
        return 0
    from .tts.base import best_backend

    backend = args.backend or best_backend(spec) or next(iter(spec.backends))
    groups = None
    if args.voices:
        groups = args.voices.split(",")
    elif args.quant:
        groups = [args.quant]
    elif spec.backends[backend].group_mode == "any" and spec.backends[backend].groups:
        groups = [next(iter(spec.backends[backend].groups))]

    def show(p) -> None:
        eta = "" if p.eta_seconds == float("inf") else f" ETA {int(p.eta_seconds)}s"
        sys.stderr.write(f"\r{p.fraction * 100:5.1f}% {_human(p.done)}/{_human(p.total)} {p.file[-40:]:40}{eta}   ")

    cancel = threading.Event()
    try:
        root = download.download(spec.id, backend, groups, progress=show, cancel=cancel)
    except KeyboardInterrupt:
        cancel.set()
        print("\nCancelled; run again to resume.")
        return 130
    print(f"\nInstalled to {root}")
    return 0


def _engine_and_voice(model: str, voice_id: str | None, backend: str | None, english: str = "spell"):
    from .tts import catalog
    from .tts.base import create_engine

    spec = catalog.get(model)
    opts = {"english_words": english} if spec.id == "nara-mini-v1" else {}
    engine = create_engine(spec.id, backend, **opts)
    engine.load(lambda m: print(m, file=sys.stderr))
    voices = engine.voices()
    if not voices:
        raise SystemExit(f"{spec.display_name} has no installed voices.")
    if voice_id:
        match = [v for v in voices if v.id == voice_id or v.name.lower() == voice_id.lower()]
        if not match:
            raise SystemExit(f"Unknown voice {voice_id!r}; available: {', '.join(v.id for v in voices)}")
        return engine, match[0]
    return engine, voices[0]


def cmd_speak(args) -> int:
    import time

    import numpy as np

    from .audio.export import join, write_mp3, write_wav
    from .text.splitter import make_segments
    from .tts import catalog

    engine, voice = _engine_and_voice(args.model, args.voice, args.backend, args.english)
    spec = catalog.get(args.model)
    text = args.text if args.text != "-" else sys.stdin.read()
    segs = make_segments(text, spec.max_segment_chars, spec.target_segment_chars, spec.merge_below)
    pieces = []
    t0 = time.perf_counter()
    for s in segs:
        audio = engine.synthesize(s.text, voice, threading.Event())
        pieces.append((audio, s.pause_after))
        print(f"  [{s.index}] {audio.size / engine.sample_rate:.2f}s  {s.text}", file=sys.stderr)
    samples = join(pieces, engine.sample_rate)
    elapsed = time.perf_counter() - t0
    dur = samples.size / engine.sample_rate
    out = Path(args.output)
    if out.suffix.lower() == ".mp3":
        write_mp3(out, samples, engine.sample_rate)
    else:
        write_wav(out, samples, engine.sample_rate)
    print(f"Saved {dur:.2f}s of audio to {out} (RTF {elapsed / max(dur, 1e-6):.2f})")
    engine.close()
    return 0 if np.isfinite(samples).all() else 1


def cmd_export(args) -> int:
    from .exporter import Exporter
    from .library import Library
    from .tts.worker import TTSWorker

    lib = Library()
    rec = lib.import_book(args.epub)
    chapters = parse_chapters(args.chapters, len(rec.chapter_titles))
    engine, voice = _engine_and_voice(args.model, args.voice, args.backend, args.english)
    worker = TTSWorker(engine_factory=lambda *_a, **_k: engine)
    worker.set_model(args.model).result()
    exp = Exporter(lib, worker)
    output = "both" if args.both else ("single" if args.single_file else "per_chapter")

    def show(job) -> None:
        eta = job.eta_seconds
        sys.stderr.write(f"\r{job.status:9} {job.done_count}/{len(job.chapters)} chapters "
                         f"{job.progress * 100:5.1f}%{'' if eta is None else f' ETA {int(eta)}s'}   ")

    exp.on_change = show
    job = exp.enqueue(rec.id, chapters, Path(args.out), args.model, voice, output, args.bitrate)
    try:
        exp.wait()
    except KeyboardInterrupt:
        exp.cancel()
        exp.wait(10)
        print("\nCancelled; run again to resume.")
        return 130
    print()
    if job.status != "done":
        print(f"Export {job.status}: {job.error}", file=sys.stderr)
        return 1
    for p in job.outputs:
        print(p)
    worker.shutdown()
    return 0


def cmd_split(args) -> int:
    from .text.splitter import make_segments
    from .tts import catalog

    spec = catalog.get(args.model)
    for s in make_segments(args.text, spec.max_segment_chars, spec.target_segment_chars, spec.merge_below):
        print(f"{s.paragraph}:{s.index} [{s.char_start}:{s.char_end}] {s.text}")
    return 0


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if not argv or argv[0].startswith("-psn") or argv[0] == "gui":
        from .app import run

        return run(argv[1:] if argv and argv[0] == "gui" else [])

    p = argparse.ArgumentParser(prog="sarphat", description="Burmese EPUB read-aloud and MP3 export")
    sub = p.add_subparsers(dest="cmd", required=True)

    m = sub.add_parser("models", help="list, download or remove TTS models")
    m.add_argument("action", choices=["list", "download", "remove"])
    m.add_argument("model", nargs="?", default="nara-mini-v1")
    m.add_argument("--backend")
    m.add_argument("--voices", help="Nara voices to fetch, comma separated")
    m.add_argument("--quant", choices=["Q8_0", "Q4_K_M"], help="Howard GGUF quantization")
    m.set_defaults(fn=cmd_models)

    for name, fn in (("speak", cmd_speak), ("export", cmd_export)):
        s = sub.add_parser(name)
        if name == "speak":
            s.add_argument("text", help='text to speak, or "-" for stdin')
            s.add_argument("-o", "--output", default="speech.wav")
        else:
            s.add_argument("epub")
            s.add_argument("--chapters", default="all")
            s.add_argument("--out", default=".")
            s.add_argument("--single-file", action="store_true")
            s.add_argument("--both", action="store_true")
            s.add_argument("--bitrate", type=int, default=64, choices=[64, 96, 128])
        s.add_argument("--model", default="nara-mini-v1")
        s.add_argument("--voice")
        s.add_argument("--backend")
        s.add_argument("--english", choices=["skip", "spell"], default="spell")
        s.set_defaults(fn=fn)

    sp = sub.add_parser("split", help="show how text is segmented")
    sp.add_argument("text")
    sp.add_argument("--model", default="nara-mini-v1")
    sp.set_defaults(fn=cmd_split)

    args = p.parse_args(argv)
    return args.fn(args)


if __name__ == "__main__":
    raise SystemExit(main())
