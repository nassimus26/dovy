"""plate_smart.py VIDEO OUT.png: the empty background, from the first frame of the desktop video (nothing is drawn yet
but the header). Its label is covered with the same rows 540 px to the left (ten steps of the dot grid)."""
import subprocess, sys
from PIL import Image, ImageDraw
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", sys.argv[1], "-frames:v", "1", sys.argv[2]], check=True)
p = Image.open(sys.argv[2]).convert("RGB")
p.paste(p.crop((1000, 76, 1290, 128)), (1540, 76))
ImageDraw.Draw(p).rectangle((100, 168, 108, 171), fill=p.getpixel((400, 169)))
p.save(sys.argv[2])
