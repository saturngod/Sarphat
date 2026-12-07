import os

import pytest

from sarphat.tts import catalog, download
from sarphat.tts.nara_frontend.latin import strip_latin, to_phonemes
from sarphat.tts.nara_onnx import split_speech


def test_catalog_shape():
    assert set(catalog.MODELS) == {"howard-0.6b", "nara-mini-v1"}
    nara = catalog.get("nara-mini-v1")
    assert set(nara.backends["onnx"].groups) == {"shoon", "thazin", "ko-banyar", "htet-myat"}
    assert nara.backends["onnx"].size(["shoon"]) < 200_000_000
    howard = catalog.get("howard-0.6b")
    assert howard.backends["gguf"].size(["Q4_K_M"]) == 920_055_648 + sum(
        f.size for f in howard.backends["gguf"].common if not f.path.startswith("gguf/"))
    assert all(spec.sample_rate == 24000 for spec in catalog.MODELS.values())


def test_install_state(isolated_home):
    nara = catalog.get("nara-mini-v1")
    assert not download.is_installed(nara, "onnx")
    for f in nara.backends["onnx"].files(["thazin"]):
        p = download.local_path(nara.id, "onnx", f)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(b"x")
    assert download.is_installed(nara, "onnx")
    assert download.installed_groups(nara, "onnx") == ["thazin"]
    assert download.disk_usage() > 0
    download.remove(nara.id, "onnx", ["thazin"])
    assert download.installed_groups(nara, "onnx") == []


@pytest.mark.skipif(not os.environ.get("SARPHAT_NETWORK_TESTS"), reason="network")
def test_remote_files_exist():
    import requests

    for spec in catalog.MODELS.values():
        for bf in spec.backends.values():
            for f in bf.files():
                r = requests.head(download._url(bf, f), allow_redirects=True, timeout=30)
                assert r.status_code == 200, f.path


def test_latin_handling():
    assert strip_latin("BBC က hello ပြော။") == "ဘီ ဘီ စီ က ပြော။"
    assert strip_latin("BBC က hello ပြော။", "skip") == "က ပြော။"
    ph = to_phonemes("Ko Aung က hello ပြောသည်။")
    assert "ko→ ʔaʊɴ→" in ph and "h" not in ph.replace("ʰ", "")


def test_nara_split_speech():
    long = "က" * 450
    assert all(len(p) <= 200 for p in split_speech(long))
