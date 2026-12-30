"""Check tools/site/release_index.py: the index read from the recorded GitHub
answer (editors/test/fixtures), and the mirrored archives checked against
their SHA-256. Run: python3 tools/test_release_index.py"""
import hashlib
import json
import os
import sys
import tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "tools" / "site"))
import release_index as ri  # noqa: E402

recorded = json.loads((root / "editors/test/fixtures/github-releases.json").read_text())

# The index alone: drafts and releases without archives are left out, newest first.
index = ri.build(recorded, 0, "/nonexistent", fetch=lambda url: b"")
versions = [r["version"] for r in index["releases"]]
assert versions == ["0.4.0-rc.1", "0.3.0", "0.2.0", "0.1.1", "0.1.0"], versions
assert index["releases"][0]["channel"] == "prerelease"
r030 = index["releases"][1]
assert r030["date"] == "2026-12-18" and r030["channel"] == "stable"
assert {a["name"] for a in r030["assets"]} == {"dovy-linux-x64.tar.gz", "dovy-macos-arm64.tar.gz", "dovy-windows-x64.zip"}
assert all(len(a["sha256"]) == 64 and a["url"].startswith("https://github.com/") for a in r030["assets"])
assert ri.sort_key("0.4.0") > ri.sort_key("0.4.0-rc.2") > ri.sort_key("0.4.0-rc.1") > ri.sort_key("0.3.9")

# A version above GitHub's latest one still lacks files: it is left out; pre-releases stay.
ready = ri.without_unfinished(recorded, "v0.2.0")
assert [r["version"] for r in ri.build(ready, 0, "/nonexistent", fetch=lambda url: b"")["releases"]] == \
    ["0.4.0-rc.1", "0.2.0", "0.1.1", "0.1.0"]

# Mirroring: the archive is copied and checked, its URL becomes relative.
data = b"an archive"
sha = hashlib.sha256(data).hexdigest()
base = "https://github.com/nassimus26/dovy/releases/download/v0.9.0/"
release = {"tag_name": "v0.9.0", "published_at": "2026-12-22T00:00:00Z", "prerelease": False, "assets": [
    {"name": "dovy-linux-x64.tar.gz", "size": len(data), "browser_download_url": base + "dovy-linux-x64.tar.gz"},
    {"name": "SHA256SUMS", "browser_download_url": base + "SHA256SUMS"}]}
served = {base + "dovy-linux-x64.tar.gz": data, base + "SHA256SUMS": f"{sha}  dovy-linux-x64.tar.gz\n".encode()}
with tempfile.TemporaryDirectory() as stage:
    index = ri.build([release] + recorded, 1, stage, fetch=lambda url: served[url])
    e = index["releases"][0]
    assert e["sums"] == "v0.9.0/SHA256SUMS"
    a = e["assets"][0]
    assert a["url"] == "v0.9.0/dovy-linux-x64.tar.gz" and a["mirrors"] == [base + "dovy-linux-x64.tar.gz"] and a["sha256"] == sha
    assert Path(stage, "releases/v0.9.0/dovy-linux-x64.tar.gz").read_bytes() == data
    assert index["releases"][1]["assets"][0]["url"].startswith("https://"), "only the newest stable is mirrored"
    # A tampered archive stops the deploy.
    served[base + "dovy-linux-x64.tar.gz"] = b"tampered"
    os.remove(Path(stage, "releases/v0.9.0/dovy-linux-x64.tar.gz"))
    try:
        ri.build([release], 1, stage, fetch=lambda url: served[url])
        raise AssertionError("a tampered archive was mirrored")
    except SystemExit as err:
        assert "does not match" in str(err)
print("release_index: ok")
