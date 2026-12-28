"""plate_smart.py VIDEO OUT.png: the empty background, from the first frame of the desktop video (nothing is drawn yet
but the header). Its label is covered with the same rows 540 px to the left (ten steps of the dot grid)."""
import subprocess, sys
from PIL import Image, ImageDraw
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", sys.argv[1], "-frames:v", "1", sys.argv[2]], check=True)
p = Image.open(sys.argv[2]).convert("RGB")
p.paste(p.crop((1000, 76, 1290, 128)), (1540, 76))
ImageDraw.Draw(p).rectangle((100, 168, 108, 171), fill=p.getpixel((400, 169)))
p.save(sys.argv[2])
# The same without the caption box, for the closing slide: OUT-open.png. Each column runs from the row above the box to
# the row below it, and the dots of the grid are put back.
import numpy as np
a = np.asarray(p).astype("f4"); y0, y1 = 850, 1035
top = a[y0 - 12:y0].mean(0); bottom = a[y1:y1 + 12].mean(0); k = np.ones(61) / 61
top, bottom = (np.stack([np.convolve(np.pad(r[:, c], 30, mode="edge"), k, "valid") for c in range(3)], 1) for r in (top, bottom))
t = np.linspace(0, 1, y1 - y0)[:, None, None]
a[y0:y1, 90:1832] = (top * (1 - t) + bottom * t + np.random.default_rng(1).uniform(-0.5, 0.5, (y1 - y0, 1920, 1)))[:, 90:1832]
for y in range(864, y1, 54):
    for x in range(108, 1832, 54): a[y:y + 2, x:x + 2] += 38
Image.fromarray(np.clip(a, 0, 255).astype("u1")).save(sys.argv[2].replace(".png", "-open.png"))
