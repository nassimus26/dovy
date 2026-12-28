"""plates_mobile.py VIDEO WORK: the backgrounds of the phone's scenes, from frames of the published presentation-mobile.mp4."""
import subprocess, sys
import numpy as np
from PIL import Image, ImageFilter
src, work = sys.argv[1:3]

def frame(t):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", str(t), "-i", src, "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(1920, 1080, 3).astype("f4")

def wipe(a, y0, y1, x0=0, x1=1080, edge=6):
    """Fills the box from the rows just above and below it."""
    k = np.ones(61) / 61
    top, low = (np.stack([np.convolve(np.pad(np.median(r[:, :, c], 0), 30, mode="edge"), k, "valid") for c in range(3)], 1) for r in (a[y0 - edge:y0], a[y1:y1 + edge]))
    t = np.linspace(0, 1, y1 - y0)[:, None, None]
    a[y0:y1, x0:x1] = (top * (1 - t) + low * t + np.random.default_rng(1).uniform(-0.5, 0.5, (y1 - y0, 1080, 1)))[:, x0:x1]

def save(a, name): Image.fromarray(a.clip(0, 255).round().astype("u1")).save(f"{work}/{name}.png")

# the header alone: the first frame of the safety scene, smoothed under the header (the encoder left shadows there)
a = frame(24.2); a[170:230, 700:960] = a[170:230, 440:700]
soft = np.asarray(Image.fromarray(a[250:].clip(0, 255).astype("u1")).filter(ImageFilter.GaussianBlur(45))).astype("f4")
a[250:] = soft + np.random.default_rng(2).uniform(-0.8, 0.8, soft.shape[:2] + (1,)); save(a, "plate_mobile")
# the closing slide: the same with the large logo in place of the header
b = frame(297.0); c = a.copy(); c[150:250] = a[250:350]
wipe(c, 130, 260); box = b[300:510, 200:900]; k = np.clip((box.max(2) - 95) / 60, 0, 1)[:, :, None]
c[300:510, 200:900] = c[300:510, 200:900] * (1 - k) + box * k; save(c, "plate_mobile_close")
# the end of "Meet Dovy": with its code card, then without it and without the caption
a = frame(23.9); save(a, "meet_end"); wipe(a, 1385, 1640); wipe(a, 612, 922, edge=5); save(a, "plate_mobile_meet")
# "Modern ideas": its end, then without the three ideas
a = frame(45.0); save(a, "plate_mobile_ideas"); wipe(a, 680, 1225, 40, 1045); save(a, "ideas_empty")
# "Why Dovy for math and data?": without the fourth line of the card and the caption
a = frame(98.3); save(a, "math_end"); a[1254:1298, 60:1000] = a[1306:1310, 60:1000].mean((0, 1)); wipe(a, 1385, 1640); save(a, "plate_mobile_tools")
