"""ideas_smart.py VIDEO WORK: "Modern ideas. One language." with its title 10 px higher, which leaves room for the hint.
"plate" as third argument writes WORK/plate_ideas.png (the published frame at 95.0 s, title moved), the background of
the scene `ideas` of smart.html. Without it, puts the published frames from 88.767 to 92.2 s, title moved, before the
filmed ones: WORK/ideas-all/00000.png ..."""
import os, shutil, subprocess, sys
import numpy as np
from PIL import Image
src, work, UP = sys.argv[1], sys.argv[2], 10
X0, X1, Y0, Y1 = 100, 800, 366, 594                 # the box that holds the title and nothing else

def frames(start, n):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", str(start), "-i", src, "-frames:v", str(n), "-pix_fmt", "rgb24",
        "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(-1, 1080, 1920, 3)

ref = frames(95.0, 1)[0]
# the background under the title, from the rows above and below it, with the dots of the grid
above, below = (np.median(ref[a:b, X0:X1].astype("f4"), 0) for a, b in ((Y0 - 8, Y0), (Y1, Y1 + 4)))
k = np.ones(41) / 41
above, below = (np.stack([np.convolve(np.pad(r[:, c], 20, mode="edge"), k, "valid") for c in range(3)], 1) for r in (above, below))
t = np.linspace(0, 1, Y1 - Y0)[:, None, None]
back = above * (1 - t) + below * t + np.random.default_rng(1).uniform(-0.5, 0.5, (Y1 - Y0, X1 - X0, 1))

def moved(im):
    im = im.copy(); box = im[Y0:Y1, X0:X1].astype("f4")
    a = np.clip(((box - back).max(2) - 14) / 40, 0, 1)[:, :, None]          # 1 on the letters, 0 on the background
    a, box = np.roll(a, -UP, 0), np.roll(box, -UP, 0); a[-UP:] = 0
    im[Y0:Y1, X0:X1] = np.clip(back * (1 - a) + box * a + 0.5, 0, 255)
    return im

if len(sys.argv) > 3:
    Image.fromarray(moved(ref)).save(f"{work}/plate_ideas.png")
else:
    out, first, last = f"{work}/ideas-all", 2663, 2766
    shutil.rmtree(out, ignore_errors=True); os.mkdir(out)
    for i, im in enumerate(frames((first - 0.4) / 30, last - first)):
        Image.fromarray(moved(im)).save(f"{out}/{i:05}.png", compress_level=1)
    n = last - first
    for name in sorted(os.listdir(f"{work}/ideas")): os.link(f"{work}/ideas/{name}", f"{out}/{int(name[:5]) + n:05}.png")
    print(out, len(os.listdir(out)), "frames")
