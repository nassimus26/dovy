"""ideas.py desktop|mobile SRC FIRST LAST CLEAN OUT_DIR LENGTH TEXT_TOOL
The "Modern ideas. One language." scene with a longer line and its caption: frames FIRST..LAST of SRC, then its last
full frame held to LENGTH seconds. CLEAN is a frame whose caption box is empty (desktop)."""
import os, subprocess, sys
import numpy as np
from PIL import Image

kind, src, first, last, clean, out, length, tool = sys.argv[1:9]
first, last, clean, N = int(first), int(last), int(clean), round(float(length) * 30)
M = kind == "mobile"
W, H = (1080, 1920) if M else (1920, 1080)
os.makedirs(out, exist_ok=True)


def frames(a, n):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", str((a - 0.4) / 30), "-i", src, "-frames:v", str(n),
        "-pix_fmt", "rgb24", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(-1, H, W, 3).astype(np.float32)


def text(*lines):
    subprocess.run([tool, f"{out}/t.png", str(W), str(H), *lines], check=True)
    p = np.asarray(Image.open(f"{out}/t.png").convert("RGBA")).astype(np.float32)
    return p[..., :3], p[..., 3:] / 255


def over(im, layer, k):
    if k > 0:
        im[:] = im * (1 - layer[1] * k) + layer[0] * layer[1] * k


if M:
    cap = text(*[f"AvenirNext-Medium|48|center|511|{1424 + 62 * i}|{s}" for i, s in enumerate((
        "Dovy brings together the best", "ideas from modern languages,", "leaves out their drawbacks,", "and adds new ideas of its own."))])
else:
    cap = text(*[f"AvenirNext-Medium|44|center|960|{928 + 57 * i}|{s}" for i, s in enumerate((
        "Dovy brings together the best ideas from modern languages,", "leaves out their drawbacks, and adds new ideas of its own."))])
part = frames(first, last - first)
empty = frames(clean, 1)[0] if not M else None


def uncaption(im):
    """The frame without its old caption."""
    if M:
        # Between two rows that miss the background's dots (every 54 px).
        a, b = im[1370:1376].mean(0), im[1518:1524].mean(0)
        k = np.linspace(0, 1, 1518 - 1376)[:, None, None]
        im[1376:1518] = a * (1 - k) + b * k
    else:
        im[862:1022, 110:1810] = empty[862:1022, 110:1810]


hold = part[-14].copy()
uncaption(hold)
for n in range(N):
    im = part[n].copy() if n < len(part) - 14 else hold.copy()
    if n < len(part) - 14:
        uncaption(im)
    over(im, cap, min(1, max(0, n / 30 - 0.05) / 0.2))
    Image.fromarray(im.clip(0, 255).round().astype(np.uint8)).save(f"{out}/{n + 1:05}.png", compress_level=1)
print(out, N, "frames")
