"""Check what deploy.sh publishes from a folder that is behind main and holds
its own changes: the folder's edits go up, and nothing stops the deploy. It
only stages (--dry-run), in throwaway repositories.
Run: python3 tools/test_deploy.py"""
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
env = {**os.environ, "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null"}
for name in ("DOVY_DEPLOY_FROM_MAIN", "DOVY_DEPLOY_SELF", "DOVY_DEPLOY_ROOT", "DOVY_DEPLOY_STAGE"):
    env.pop(name, None)


def run(folder, *args):
    done = subprocess.run(args, cwd=folder, env=env, capture_output=True, text=True)
    assert done.returncode == 0, f"{args}\n{done.stdout}{done.stderr}"
    return done.stdout


def git(folder, *args):
    return run(folder, "git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args)


def write(folder, files):
    for path, data in files.items():
        file = folder / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(data if isinstance(data, bytes) else data.encode())


def commit(folder, files):
    write(folder, files)
    git(folder, "add", "-A")
    git(folder, "commit", "-qm", "change")


video = lambda n: b"\x00\x01video" + bytes([n]) * 50
page = "".join(f"line {n}\n" for n in range(1, 21))

with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    main, mac = tmp / "main", tmp / "mac"
    main.mkdir()
    git(main, "init", "-q", "-b", "main")
    logos = ["dovy-logo-light.svg", "dovy-logo-dark.svg", "dovy-app-icon.svg", "dovy-favicon.svg",
             "dovy-favicon-32.png", "dovy-app-icon-gradient-512.png"]
    stubs = {f"assets/logo/{name}": "x" for name in logos}
    stubs |= {f"{d}/a.md": "x" for d in ("docs", "tutorials", "spec", "docs/ai", ".claude/skills/dovy")}
    stubs |= {name: "x" for name in ("SPEC.md", "LICENSE-DOCS", "COMMERCIAL-LICENSE.md", ".claude/skills/dovy/SKILL.md",
                                     "bench/results/1-languages-linux-x64.json")}
    write(main, stubs)
    shutil.copy(root / "deploy.sh", main / "deploy.sh")
    commit(main, {
        ".gitignore": "target/\n",
        "site/old.mp4": video(1), "site/mine.mp4": video(1), "site/same.mp4": video(1), "site/calm.mp4": video(1),
        "site/videos/presentation-mobile.mp4": video(1), "site/videos/presentation.mp4": video(1),
        "site/apart.html": page, "site/clash.html": page, "site/both.html": page, "site/left.html": page,
        "site/gone.html": page, "site/away.html": page})
    commit(main, {"site/old.mp4": video(2)})
    git(tmp, "clone", "-q", str(main), str(mac))

    # Main moves on.
    commit(main, {
        "site/old.mp4": video(3), "site/mine.mp4": video(3), "site/same.mp4": video(3),
        "site/apart.html": page.replace("line 2\n", "main 2\n"),
        "site/clash.html": page.replace("line 2\n", "main 2\n").replace("line 18\n", "main 18\n"),
        "site/both.html": page.replace("line 2\n", "main 2\n"),
        "site/left.html": page.replace("line 2\n", "main 2\n")})
    git(main, "rm", "-q", "site/away.html")
    git(main, "commit", "-qm", "change")

    # The folder has its own changes: one committed and not pushed, the others not committed.
    commit(mac, {"site/both.html": page.replace("line 18\n", "mac 18\n")})
    write(mac, {
        "site/old.mp4": video(1),                                   # an older version of main's own file
        "site/mine.mp4": video(9),                                  # a new video, where main changed it too
        "site/same.mp4": video(3),                                  # what main has now
        "site/calm.mp4": video(9),                                  # main has not touched it
        "site/new page.html": "new\n",
        "site/apart.html": page.replace("line 18\n", "mac 18\n"),
        "site/clash.html": page.replace("line 2\n", "mac 2\n"),
        "site/away.html": page + "mac\n"})                          # deleted on main
    (mac / "site/gone.html").unlink()
    before = git(mac, "status", "--porcelain")

    said = run(mac, "./deploy.sh", "--dry-run")
    stage = mac / "target/site"
    read = lambda name: (stage / name).read_bytes()
    text = lambda name: read(name).decode()
    assert read("old.mp4") == video(3), said
    assert read("mine.mp4") == video(9), said
    assert read("same.mp4") == video(3), said
    assert read("calm.mp4") == video(9), said
    assert text("new page.html") == "new\n", said
    assert text("apart.html") == page.replace("line 2\n", "main 2\n").replace("line 18\n", "mac 18\n"), said
    assert text("clash.html") == page.replace("line 2\n", "mac 2\n").replace("line 18\n", "main 18\n"), said
    assert text("both.html") == page.replace("line 2\n", "main 2\n").replace("line 18\n", "mac 18\n"), said
    assert text("left.html") == page.replace("line 2\n", "main 2\n"), said
    assert text("away.html") == page + "mac\n", said
    assert not (stage / "gone.html").exists(), said
    assert not (stage / "videos/presentation-mobile.mp4").exists(), "it is served from the video host"
    held = next(line for line in (root / "deploy.sh").read_text().splitlines() if line.startswith("held="))
    assert (stage / "videos/presentation.mp4").exists() == ("videos/presentation.mp4" not in held), "a video that waits is not published"
    assert "older version" in said and "in place of main's change" in said, said
    assert git(mac, "status", "--porcelain") == before, "the folder itself is left as it was"

    # On another branch, commits that are not on main stay out.
    git(mac, "stash", "-q", "-u")
    git(mac, "checkout", "-q", "-b", "work")
    said = run(mac, "./deploy.sh", "--dry-run")
    assert text("both.html") == page.replace("line 2\n", "main 2\n"), said

    # A folder that is behind runs main's script, on its own files.
    commit(main, {"deploy.sh": (main / "deploy.sh").read_text().replace("Publishing origin/main", "Newer: publishing")})
    write(mac, {"site/calm.mp4": video(8)})
    said = run(mac, "./deploy.sh", "--dry-run")
    assert "Newer: publishing" in said and read("calm.mp4") == video(8), said

print("deploy.sh: ok")
