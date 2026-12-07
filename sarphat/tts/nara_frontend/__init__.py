"""Nara Mini v1 text frontend, vendored from https://huggingface.co/YeeNyunn/nara-mini-v1
(revision 3bb67349a64aa700c48964687f02c69635d4eeb9, folder `frontend/`).

Copyright 2026 Nara contributors — Apache License 2.0 (see LICENSE and NOTICE in
this folder).

Changes in Sarphat (Apache-2.0 §4(b)):
- `english.py` is not vendored: Sarphat runs Nara Burmese-only, so Misaki /
  eSpeak are never imported. Latin text is handled by `latin.py` (new file,
  Sarphat's own) before `phonemize`.
- `__init__.py` (this file) is new. All other files are unmodified.
"""
