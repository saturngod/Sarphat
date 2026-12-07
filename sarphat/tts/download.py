"""Model downloads: resumable per-file HTTP downloads from the Hugging Face Hub,
with byte progress, cancel, SHA-256 verification, delete and disk usage.

Files go to `<data>/models/<model id>/<backend>/<repo path>`. A partial file
is kept as `<name>.part` and resumed with an HTTP Range request.
"""

from __future__ import annotations

import hashlib
import os
import shutil
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from .. import paths
from .catalog import BackendFiles, ModelSpec, RemoteFile, get

CHUNK = 1 << 20


class DownloadCancelled(Exception):
    pass


class DownloadError(Exception):
    pass


@dataclass
class Progress:
    done: int
    total: int
    file: str
    file_done: int
    file_total: int
    bytes_per_second: float

    @property
    def fraction(self) -> float:
        return self.done / self.total if self.total else 0.0

    @property
    def eta_seconds(self) -> float:
        if self.bytes_per_second <= 0:
            return float("inf")
        return max(0.0, (self.total - self.done) / self.bytes_per_second)


def backend_dir(model_id: str, backend: str) -> Path:
    return paths.models_dir() / model_id / backend


def local_path(model_id: str, backend: str, f: RemoteFile) -> Path:
    return backend_dir(model_id, backend) / f.path


def _url(bf: BackendFiles, f: RemoteFile) -> str:
    from huggingface_hub import hf_hub_url

    return hf_hub_url(
        f.repo or bf.repo, f.path, repo_type=None if f.repo_type == "model" else f.repo_type,
        revision=f.revision or bf.revision,
    )


def _headers() -> dict[str, str]:
    try:
        from huggingface_hub.utils import build_hf_headers

        return build_hf_headers(library_name="sarphat")
    except Exception:  # pragma: no cover
        return {"user-agent": "sarphat"}


def installed_groups(spec: ModelSpec, backend: str) -> list[str]:
    bf = spec.backends[backend]
    return [g for g, files in bf.groups.items() if all(local_path(spec.id, backend, f).exists() for f in files)]


def is_installed(spec: ModelSpec | str, backend: str, groups: list[str] | None = None) -> bool:
    """Common files present and (given groups, else at least one group if any exist) installed."""
    spec = get(spec) if isinstance(spec, str) else spec
    bf = spec.backends.get(backend)
    if bf is None:
        return False
    if not all(local_path(spec.id, backend, f).exists() for f in bf.common):
        return False
    have = installed_groups(spec, backend)
    if groups is not None:
        return all(g in have for g in groups)
    return bool(have) if bf.groups else True


def installed_backends(spec: ModelSpec | str) -> list[str]:
    spec = get(spec) if isinstance(spec, str) else spec
    return [b for b in spec.backends if is_installed(spec, b)]


def disk_usage(model_id: str | None = None) -> int:
    root = paths.models_dir() / model_id if model_id else paths.models_dir()
    if not root.exists():
        return 0
    return sum(p.stat().st_size for p in root.rglob("*") if p.is_file())


def free_space(path: Path | None = None) -> int:
    path = path or paths.models_dir()
    return shutil.disk_usage(path).free


def sha256_file(path: Path, cancel: threading.Event | None = None) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while chunk := fh.read(CHUNK * 4):
            if cancel is not None and cancel.is_set():
                raise DownloadCancelled()
            h.update(chunk)
    return h.hexdigest()


def remove(model_id: str, backend: str | None = None, groups: list[str] | None = None) -> None:
    """Delete a model, one backend of it, or some groups (voices / quantizations)."""
    spec = get(model_id)
    if backend and groups:
        for g in groups:
            for f in spec.backends[backend].groups.get(g, ()):
                try:
                    local_path(model_id, backend, f).unlink()
                except OSError:
                    pass
        return
    target = backend_dir(model_id, backend) if backend else paths.models_dir() / model_id
    shutil.rmtree(target, ignore_errors=True)


def download(
    model_id: str,
    backend: str,
    groups: list[str] | None = None,
    progress: Callable[[Progress], None] | None = None,
    cancel: threading.Event | None = None,
    verify: bool = True,
    retries: int = 3,
) -> Path:
    """Fetch every missing file for a model/backend (and the chosen groups)."""
    import requests

    spec = get(model_id)
    bf = spec.backends[backend]
    if groups is None:
        groups = [] if bf.group_mode == "one" else list(bf.groups)
        if bf.group_mode == "one" and bf.groups:
            groups = [next(iter(bf.groups))]
    files = bf.files(groups)
    total = sum(f.size for f in files)
    root = backend_dir(model_id, backend)
    root.mkdir(parents=True, exist_ok=True)

    missing = [f for f in files if not local_path(model_id, backend, f).exists()]
    need = sum(f.size for f in missing) - sum(
        (local_path(model_id, backend, f).with_name(local_path(model_id, backend, f).name + ".part")).stat().st_size
        for f in missing
        if local_path(model_id, backend, f).with_name(local_path(model_id, backend, f).name + ".part").exists()
    )
    if need > 0 and free_space(root) < need + 50_000_000:
        raise DownloadError(
            f"{spec.display_name} needs {need / 1e9:.1f} GB free disk space — "
            f"{free_space(root) / 1e9:.1f} GB available."
        )

    done = total - sum(f.size for f in missing)
    started = time.monotonic()
    fetched = 0
    session = requests.Session()
    headers = _headers()

    def report(name: str, fdone: int, ftotal: int) -> None:
        if progress is None:
            return
        elapsed = max(1e-3, time.monotonic() - started)
        progress(Progress(min(done + fdone, total), total, name, fdone, ftotal, fetched / elapsed))

    for f in missing:
        dest = local_path(model_id, backend, f)
        dest.parent.mkdir(parents=True, exist_ok=True)
        part = dest.with_name(dest.name + ".part")
        url = _url(bf, f)
        attempt = 0
        while True:
            if cancel is not None and cancel.is_set():
                raise DownloadCancelled()
            have = part.stat().st_size if part.exists() else 0
            h = dict(headers)
            if have:
                h["Range"] = f"bytes={have}-"
            try:
                with session.get(url, headers=h, stream=True, timeout=(15, 60), allow_redirects=True) as r:
                    if r.status_code == 416:  # already complete
                        pass
                    elif r.status_code not in (200, 206):
                        raise DownloadError(f"Download of {f.path} failed: HTTP {r.status_code}")
                    else:
                        if r.status_code == 200 and have:
                            have = 0  # server ignored the range: start over
                        mode = "ab" if have else "wb"
                        ftotal = int(r.headers.get("content-length", 0)) + have or f.size
                        last = 0.0
                        with open(part, mode) as out:
                            fdone = have
                            for chunk in r.iter_content(CHUNK):
                                if cancel is not None and cancel.is_set():
                                    raise DownloadCancelled()
                                out.write(chunk)
                                fdone += len(chunk)
                                fetched += len(chunk)
                                now = time.monotonic()
                                if now - last > 0.2:
                                    last = now
                                    report(f.path, fdone, ftotal)
                break
            except DownloadCancelled:
                raise
            except (requests.RequestException, OSError) as exc:
                attempt += 1
                if attempt > retries:
                    raise DownloadError(f"Network error while downloading {f.path}: {exc}") from exc
                time.sleep(min(10, 2**attempt))

        if verify and f.sha256:
            report(f.path + " (verifying)", f.size, f.size)
            digest = sha256_file(part, cancel)
            if digest != f.sha256:
                part.unlink(missing_ok=True)
                raise DownloadError(f"Checksum mismatch for {f.path}; the partial file was removed, please retry.")
        os.replace(part, dest)
        done += f.size
        report(f.path, f.size, f.size)
    if progress is not None:
        progress(Progress(total, total, "", 0, 0, 0.0))
    return root
